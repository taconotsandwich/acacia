use acacia_core::Color;
use acacia_text::{FontStyle, TextDecorationLine, TextDecorationStyle, TextDecorationThickness};
use acacia_ui_api::{UIBackgroundRepeatStyle, UIFillRule, UIRadialGradientShape, UIStateId};
use cssparser::{
    AtRuleParser, BasicParseErrorKind, CowRcStr, DeclarationParser, ParseError, ParseErrorKind, Parser,
    QualifiedRuleParser, RuleBodyItemParser, SourceLocation, StyleSheetParser, Token,
};

use crate::font_face::FontFaceRule;
use crate::keyframes::KeyframesRule;
use crate::layer::{LayerDeclaration, LayerSegment};
use crate::media::container::{ContainerCondition, QueryContainers};
use crate::media::parse::{container_condition, media_condition};
use crate::media::{MediaCondition, MediaEnvironment};
use crate::property::*;
use crate::selector::{CanonicalSelector, parse_selectors};
use crate::specified::{self, Declaration, SpecifiedOrigin};

pub(crate) mod advanced;
pub(crate) mod animation;
mod at_rule;
pub(crate) mod clip_path;
pub(crate) mod color;
pub(crate) mod filter;
mod font_face;
pub(crate) mod gradient;
pub(crate) mod grid_tracks;
mod keyframes;
pub(crate) mod shorthand;
mod supports;
pub(crate) mod text_paint;
pub(crate) mod transform;
pub(crate) mod values;

use advanced::*;
use animation::*;
use color::*;
use values::*;

#[derive(Debug, Clone, thiserror::Error)]
pub enum StyleParseError {
    #[error("failed to parse stylesheet: {0}")]
    Parse(String),
}

/// A 1-based source position within a stylesheet, for author-facing
/// diagnostics. Columns are counted in UTF-16 code units, matching the
/// underlying CSS tokenizer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CssLocation {
    pub line: u32,
    pub column: u32,
}

/// Why the runtime CSS parser dropped a rule or declaration.
///
/// The runtime never repairs bad CSS — it drops exactly what it dropped before,
/// and now says why, so an author can act instead of staring at a
/// silently-ignored rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CssDropReason {
    /// A property name the runtime does not implement.
    UnknownProperty,
    /// A recognized property whose value could not be parsed.
    UnsupportedValue,
    /// A rule whose selector list could not be parsed or is unsupported.
    UnsupportedSelector,
    /// An at-rule (`@media`, `@keyframes`, `@font-face`, …) the runtime does
    /// not implement.
    UnsupportedAtRule,
    /// Malformed CSS the tokenizer or grammar rejected (a rule with no block,
    /// stray tokens, an unterminated block, and the like).
    MalformedSyntax,
}

impl CssDropReason {
    /// A short, stable machine-facing slug (useful for grouping or telemetry).
    pub fn slug(self) -> &'static str {
        match self {
            CssDropReason::UnknownProperty => "unknown-property",
            CssDropReason::UnsupportedValue => "unsupported-value",
            CssDropReason::UnsupportedSelector => "unsupported-selector",
            CssDropReason::UnsupportedAtRule => "unsupported-at-rule",
            CssDropReason::MalformedSyntax => "malformed-syntax",
        }
    }
}

/// A single author-facing diagnostic describing CSS the runtime parsed, could
/// not honor, and dropped. Carries what was dropped, why, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CssDiagnostic {
    /// What kind of construct was dropped and why.
    pub reason: CssDropReason,
    /// Where the drop occurred within the stylesheet source.
    pub location: CssLocation,
    /// The property name, when the dropped construct is a declaration.
    pub property: Option<String>,
    /// The raw source snippet that was dropped (declaration, selector, or
    /// rule), whitespace-normalized and length-capped for readability.
    pub snippet: String,
}

impl std::fmt::Display for CssDiagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match (self.reason, &self.property) {
            (CssDropReason::UnknownProperty, Some(p)) => write!(f, "unknown property `{p}`")?,
            (CssDropReason::UnsupportedValue, Some(p)) => write!(f, "unsupported value for `{p}`")?,
            (CssDropReason::UnknownProperty, None) => write!(f, "unknown property")?,
            (CssDropReason::UnsupportedValue, None) => write!(f, "unsupported value")?,
            (CssDropReason::UnsupportedSelector, _) => write!(f, "unsupported selector")?,
            (CssDropReason::UnsupportedAtRule, _) => write!(f, "unsupported at-rule")?,
            (CssDropReason::MalformedSyntax, _) => write!(f, "malformed CSS")?,
        }
        write!(f, " at line {}, column {}", self.location.line, self.location.column)?;
        if !self.snippet.is_empty() {
            write!(f, " (dropped `{}`)", self.snippet)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct StyleRule {
    pub selectors: Vec<CanonicalSelector>,
    pub declarations: Vec<Declaration>,
    /// The media condition the rule was written under, when it stands inside
    /// a `@media` block. A rule written outside one applies on every surface.
    pub condition: Option<MediaCondition>,
    /// The container conditions the rule was written under, outermost first,
    /// one per `@container` block it stands inside. All of them have to hold.
    pub containers: Vec<ContainerCondition>,
    /// The cascade layer path the rule belongs to, outermost segment first.
    /// Empty for an unlayered rule.
    pub layer: Vec<LayerSegment>,
}

impl StyleRule {
    /// Whether this rule applies on `environment`.
    ///
    /// A rule under a condition applies exactly while the condition holds; the
    /// cascade asks this before it matches a selector, so a block that is not
    /// in force costs nothing to skip.
    pub fn applies_in(&self, environment: MediaEnvironment) -> bool {
        match &self.condition {
            Some(condition) => condition.matches(environment),
            None => true,
        }
    }

    /// Whether this rule applies to the element at `element`.
    ///
    /// Every `@container` block the rule stands inside asks its question of a
    /// box found from that element, so unlike a media condition this is asked
    /// per element rather than once per surface.
    pub fn applies_to(&self, containers: &dyn QueryContainers, element: acacia_core::Entity) -> bool {
        self.containers
            .iter()
            .all(|condition| condition.matches(containers, element))
    }

    pub fn custom_states(&self) -> Vec<UIStateId> {
        let mut states = Vec::new();
        for selector in &self.selectors {
            selector.collect_custom_states(&mut states);
        }
        states
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Stylesheet {
    pub rules: crate::StyleRules,
    /// The `@keyframes` rules the sheet declares, in authored order. They head
    /// no style rules and match no element: an element runs one by naming it in
    /// `animation-name`.
    pub keyframes: Vec<KeyframesRule>,
    /// The `@font-face` rules declared by the sheet, in authored order.
    pub font_faces: Vec<FontFaceRule>,
    /// The `@layer` declarations encountered in the sheet, in authored order.
    pub layer_order: Vec<LayerDeclaration>,
}

pub fn parse_stylesheet(css: &str) -> Result<Stylesheet, StyleParseError> {
    Ok(parse_stylesheet_with_diagnostics(css).0)
}

/// Parse a stylesheet, also returning an author-facing diagnostic for every
/// rule and declaration the runtime dropped (unknown property, unsupported
/// value, unsupported selector or at-rule, malformed syntax).
///
/// The returned [`Stylesheet`] is byte-for-byte identical to what
/// [`parse_stylesheet`] produces — diagnostics are purely additive and never
/// change which rules or declarations apply. Diagnostics are sorted by source
/// position.
pub fn parse_stylesheet_with_diagnostics(css: &str) -> (Stylesheet, Vec<CssDiagnostic>) {
    let mut parser = Parser::new(css);
    let mut rule_parser = TopLevelParser::default();
    let mut rules = Vec::new();
    let mut diagnostics = Vec::new();
    {
        let iter = StyleSheetParser::new(&mut parser, &mut rule_parser);
        for result in iter {
            match result {
                Ok(rule) => rules.extend(rule),
                // Rule-level drop: bad selector, unsupported at-rule, or a
                // malformed/blockless rule.
                Err((err, slice, location)) => diagnostics.push(diagnostic_from(err, slice, location)),
            }
        }
    }
    // Declaration-level drops are collected inside `parse_block`; merge them and
    // present everything in source order.
    diagnostics.append(&mut rule_parser.diagnostics);
    diagnostics.sort_by_key(|d| (d.location.line, d.location.column));
    let keyframes = std::mem::take(&mut rule_parser.keyframes);
    let font_faces = std::mem::take(&mut rule_parser.font_faces);
    let layer_order = std::mem::take(&mut rule_parser.layer_order);
    (
        Stylesheet {
            rules: rules.into(),
            keyframes,
            font_faces,
            layer_order,
        },
        diagnostics,
    )
}

pub fn parse_inline_style(style: &str) -> Vec<Declaration> {
    parse_inline_style_with_diagnostics(style).0
}

/// Rewrite every `url(...)` target in `css` using `rebase`, keeping surrounding
/// tokens and whitespace unchanged.
pub fn rebase_css_urls(css: &str, mut rebase: impl FnMut(&str) -> String) -> String {
    let mut parser = Parser::new(css);
    let mut out = String::with_capacity(css.len());
    let mut copied = 0usize;
    rebase_url_stream(css, &mut parser, &mut rebase, &mut out, &mut copied);
    out.push_str(&css[copied..]);
    out
}

fn rebase_url_stream<'i>(
    source: &str,
    parser: &mut Parser<'i>,
    rebase: &mut impl FnMut(&str) -> String,
    out: &mut String,
    copied: &mut usize,
) {
    loop {
        let token_start = parser.position().byte_index();
        let Ok(token) = parser.next_including_whitespace_and_comments().cloned() else {
            break;
        };
        let token_end = parser.position().byte_index();
        match token {
            Token::UnquotedUrl(url) => {
                let target = url.as_ref().trim();
                let rebased = rebase(target);
                if rebased != target {
                    out.push_str(&source[*copied..token_start]);
                    push_quoted_url(out, &rebased);
                    *copied = token_end;
                }
            }
            Token::Function(name) if name.eq_ignore_ascii_case("url") => {
                let mut inner_url: Option<String> = None;
                let _ = parser.parse_nested_block(|nested| -> Result<(), ParseError<()>> {
                    nested.skip_whitespace();
                    if let Ok(s) = nested.expect_string() {
                        let candidate = s.as_ref().trim().to_owned();
                        nested.skip_whitespace();
                        if nested.is_exhausted() {
                            inner_url = Some(candidate);
                        }
                    }
                    while nested.next().is_ok() {}
                    Ok(())
                });
                let full_end = parser.position().byte_index();
                if let Some(target) = inner_url {
                    let rebased = rebase(&target);
                    if rebased != target {
                        out.push_str(&source[*copied..token_start]);
                        push_quoted_url(out, &rebased);
                        *copied = full_end;
                    }
                }
            }
            Token::Function(_) | Token::ParenthesisBlock | Token::SquareBracketBlock | Token::CurlyBracketBlock => {
                let _ = parser.parse_nested_block(|nested| -> Result<(), ParseError<()>> {
                    rebase_url_stream(source, nested, rebase, out, copied);
                    Ok(())
                });
            }
            _ => {}
        }
    }
}

fn push_quoted_url(out: &mut String, url: &str) {
    out.push_str("url(\"");
    for ch in url.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            _ => out.push(ch),
        }
    }
    out.push_str("\")");
}

/// Parse an authored selector list and attach already parsed declarations.
pub fn parse_style_rule(
    selector: &str,
    condition: Option<MediaCondition>,
    containers: Vec<ContainerCondition>,
    declarations: Vec<Declaration>,
) -> Result<StyleRule, StyleParseError> {
    let mut parser = Parser::new(selector);
    let selectors = parse_selectors(&mut parser).map_err(|error| StyleParseError::Parse(format!("{error:?}")))?;
    Ok(StyleRule {
        selectors,
        declarations,
        condition,
        containers,
        layer: Vec::new(),
    })
}

/// Read a `@media` prelude into the condition it states.
///
/// This is the one reading of a media condition: the stylesheet parser calls
/// it where a `@media` rule is written, and a consumer storing rules outside
/// this crate calls it for the text a stored condition was written back as.
pub fn parse_media_condition(css: &str) -> Result<MediaCondition, StyleParseError> {
    whole_condition(css, media_condition)
        .map_err(|()| StyleParseError::Parse(format!("unsupported media condition `{css}`")))
}

/// Read a `@container` prelude into the container it names and what it asks
/// of that container's box.
///
/// The counterpart of [`parse_media_condition`] for the other conditional
/// at-rule, and read by the same grammar: a stored condition round-trips
/// through the text a [`ContainerCondition`] writes itself as.
pub fn parse_container_condition(css: &str) -> Result<ContainerCondition, StyleParseError> {
    whole_condition(css, container_condition)
        .map_err(|()| StyleParseError::Parse(format!("unsupported container condition `{css}`")))
}

/// Read the whole of `css` with `condition`, refusing anything left over.
fn whole_condition<T>(css: &str, condition: impl for<'i> FnOnce(&mut Parser<'i>) -> Result<T, ()>) -> Result<T, ()> {
    let mut parser = Parser::new(css);
    let value = condition(&mut parser)?;
    parser.is_exhausted().then_some(value).ok_or(())
}

/// Parse the declarations of an inline `style="…"` attribute, also returning a
/// diagnostic for each dropped declaration. The declaration list is identical
/// to what [`parse_inline_style`] produces.
pub fn parse_inline_style_with_diagnostics(style: &str) -> (Vec<Declaration>, Vec<CssDiagnostic>) {
    let mut parser = Parser::new(style);
    let mut decl_parser = PropertyParser;
    let iter = cssparser::RuleBodyParser::new(&mut parser, &mut decl_parser);
    let mut declarations = Vec::new();
    let mut diagnostics = Vec::new();
    for result in iter {
        match result {
            Ok(expanded) => declarations.extend(expanded),
            Err((err, slice, location)) => diagnostics.push(diagnostic_from(err, slice, location)),
        }
    }
    (declarations, diagnostics)
}

/// Build an author-facing diagnostic from a dropped rule/declaration: the
/// cssparser error (whose custom payload carries our classification) plus the
/// raw source slice that was dropped.
fn diagnostic_from(err: ParseError<DropPayload>, snippet: &str, location: SourceLocation) -> CssDiagnostic {
    let location = css_location(location);
    let (reason, property) = match err.kind {
        ParseErrorKind::Custom(DropPayload::UnknownProperty(name)) => (CssDropReason::UnknownProperty, Some(name)),
        ParseErrorKind::Custom(DropPayload::UnsupportedValue(name)) => (CssDropReason::UnsupportedValue, Some(name)),
        ParseErrorKind::Custom(DropPayload::UnsupportedSelector) => (CssDropReason::UnsupportedSelector, None),
        ParseErrorKind::Basic(BasicParseErrorKind::AtRuleInvalid)
        | ParseErrorKind::Basic(BasicParseErrorKind::AtRuleBodyInvalid) => (CssDropReason::UnsupportedAtRule, None),
        ParseErrorKind::Basic(_) => (CssDropReason::MalformedSyntax, None),
    };
    CssDiagnostic {
        reason,
        location,
        property,
        snippet: tidy_snippet(snippet),
    }
}

/// Convert a cssparser source location (0-based line, 1-based column) into a
/// 1-based author-facing location.
fn css_location(loc: SourceLocation) -> CssLocation {
    CssLocation {
        line: loc.line + 1,
        column: loc.column,
    }
}

/// Whitespace-normalize a dropped source slice and cap its length so a
/// diagnostic stays a single readable line.
fn tidy_snippet(raw: &str) -> String {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let collapsed = collapsed.trim_end_matches(';').trim().to_owned();
    const MAX_CHARS: usize = 120;
    if collapsed.chars().count() > MAX_CHARS {
        let truncated: String = collapsed.chars().take(MAX_CHARS).collect();
        format!("{truncated}...")
    } else {
        collapsed
    }
}

/// Read `css` with the grammar of the property named `name`, into the
/// canonical longhands it sets.
///
/// This is the one reading of a value's component values: the parser calls it
/// where a declaration is written, and the cascade calls it for a value whose
/// meaning was not known until the declaration won.
pub(crate) fn parse_property_value(name: &str, css: &str) -> Result<Vec<CssProperty>, PropertyError> {
    let mut parser = Parser::new(css);
    let properties = parse_property(name, &mut parser)?;
    // A declaration is all of what was written or none of it: component
    // values the grammar stopped short of are not silently dropped.
    if parser.is_exhausted() {
        Ok(properties)
    } else {
        Err(PropertyError::UnsupportedValue)
    }
}

/// Split a declaration value into its component values and whether the author
/// marked it `!important`.
///
/// `!important` is a declaration's weight, not part of its value, so it is
/// taken off before the component values are stored and never reaches the
/// grammar that reads them.
pub(crate) fn split_important(css: &str) -> (&str, bool) {
    let mut parser = Parser::new(css);
    let mut bang = None;
    loop {
        parser.skip_whitespace();
        let start = parser.position();
        match parser.next() {
            Ok(Token::Delim('!')) => bang = Some(start.byte_index()),
            Ok(Token::Function(_) | Token::ParenthesisBlock | Token::SquareBracketBlock | Token::CurlyBracketBlock) => {
                let _ = parser.parse_nested_block(|nested| -> Result<(), ParseError<()>> {
                    while nested.next().is_ok() {}
                    Ok(())
                });
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    let Some(bang) = bang else {
        return (css, false);
    };
    let mut tail = Parser::new(&css[bang..]);
    if tail.try_parse(cssparser::parse_important).is_ok() && tail.is_exhausted() {
        (&css[..bang], true)
    } else {
        (css, false)
    }
}

/// Classification the property parser returns so a dropped declaration can be
/// reported precisely.
pub(crate) enum PropertyError {
    /// The property name is not implemented by the runtime.
    Unknown,
    /// The property is recognized but its value could not be parsed.
    UnsupportedValue,
}

/// Custom `cssparser::ParseError` payload the rule and declaration parsers
/// attach, so the drop site can classify what was dropped without re-parsing.
/// The `String` holds the offending property name for declaration drops.
#[derive(Debug, Clone, PartialEq, Eq)]
enum DropPayload {
    UnknownProperty(String),
    UnsupportedValue(String),
    UnsupportedSelector,
}

/// Top-level stylesheet rule parser. Accumulates declaration-level diagnostics
/// (from `parse_block`) which the caller drains after parsing; rule-level
/// diagnostics are collected directly from the `StyleSheetParser` iterator.
#[derive(Default)]
struct TopLevelParser {
    diagnostics: Vec<CssDiagnostic>,
    /// The `@keyframes` rules read so far. They are gathered here rather than
    /// returned because an at-rule that heads no style rules has nothing to
    /// hand back through the rule iterator.
    keyframes: Vec<KeyframesRule>,
    /// The `@font-face` rules read so far, in authored order.
    font_faces: Vec<FontFaceRule>,
    /// The cascade layer declarations encountered so far, in authored order.
    layer_order: Vec<LayerDeclaration>,
    /// The enclosing `@layer` path while parsing nested blocks.
    layer_stack: Vec<LayerSegment>,
    /// Counter for unique anonymous `@layer { ... }` blocks in this sheet.
    next_anonymous_layer: u32,
}

type CssParseError = ParseError<DropPayload>;

impl<'i> QualifiedRuleParser<'i> for TopLevelParser {
    type Prelude = Vec<CanonicalSelector>;
    type QualifiedRule = Vec<StyleRule>;
    type Error = DropPayload;

    fn parse_prelude(&mut self, input: &mut Parser<'i>) -> Result<Self::Prelude, CssParseError> {
        parse_selectors(input).map_err(|_| ParseError::custom(DropPayload::UnsupportedSelector))
    }

    fn parse_block(
        &mut self,
        prelude: Self::Prelude,
        _start: &cssparser::ParserState,
        input: &mut Parser<'i>,
    ) -> Result<Self::QualifiedRule, CssParseError> {
        let mut decl_parser = PropertyParser;
        let mut declarations = Vec::new();
        let iter = cssparser::RuleBodyParser::new(input, &mut decl_parser);
        for result in iter {
            match result {
                Ok(expanded) => declarations.extend(expanded),
                Err((err, slice, location)) => self.diagnostics.push(diagnostic_from(err, slice, location)),
            }
        }
        Ok(vec![StyleRule {
            selectors: prelude,
            declarations,
            condition: None,
            containers: Vec::new(),
            layer: self.layer_stack.clone(),
        }])
    }
}

impl<'i> DeclarationParser<'i> for TopLevelParser {
    type Declaration = Vec<StyleRule>;
    type Error = DropPayload;
}

impl<'i> RuleBodyItemParser<'i, Vec<StyleRule>, DropPayload> for TopLevelParser {
    fn parse_qualified(&self) -> bool {
        true
    }
    fn parse_declarations(&self) -> bool {
        false
    }
}

struct PropertyParser;

impl<'i> AtRuleParser<'i> for PropertyParser {
    type Prelude = ();
    type AtRule = Vec<Declaration>;
    type Error = DropPayload;
}

impl<'i> QualifiedRuleParser<'i> for PropertyParser {
    type Prelude = ();
    type QualifiedRule = Vec<Declaration>;
    type Error = DropPayload;
}

impl<'i> DeclarationParser<'i> for PropertyParser {
    type Declaration = Vec<Declaration>;
    type Error = DropPayload;

    fn parse_value(
        &mut self,
        name: CowRcStr<'i>,
        input: &mut Parser<'i>,
        _declaration_start: &cssparser::ParserState,
    ) -> Result<Self::Declaration, CssParseError> {
        // The component values come first and the reading second, so the
        // declaration keeps what the author wrote and not a rendering of what
        // it was read as. Everything up to the end of the declaration is part
        // of them, save the `!important` weight.
        input.skip_whitespace();
        let start = input.position();
        let written_at = input.current_source_location();
        while input.next().is_ok() {}
        let (css, important) = split_important(input.slice_from(start));
        let origin = SpecifiedOrigin::Authored(css_location(written_at));
        specified::declarations(&name, css, origin, important).map_err(|e| {
            let payload = match e {
                PropertyError::Unknown => DropPayload::UnknownProperty(name.as_ref().to_owned()),
                PropertyError::UnsupportedValue => DropPayload::UnsupportedValue(name.as_ref().to_owned()),
            };
            ParseError::custom(payload)
        })
    }
}

impl<'i> RuleBodyItemParser<'i, Vec<Declaration>, DropPayload> for PropertyParser {
    fn parse_qualified(&self) -> bool {
        false
    }
    fn parse_declarations(&self) -> bool {
        true
    }
}

/// Parse one declaration into the canonical longhands it sets.
///
/// A shorthand is expanded here, before the cascade: it produces every
/// longhand it writes, in the order the cascade must apply them, and never
/// survives as a value of its own.
fn parse_property<'i>(name: &str, input: &mut Parser<'i>) -> Result<Vec<CssProperty>, PropertyError> {
    if let Some(expand) = shorthand::shorthand_expander(name) {
        return expand(input).map_err(|()| PropertyError::UnsupportedValue);
    }
    let descriptor = registry::descriptor_by_name_ascii_ci(name).ok_or(PropertyError::Unknown)?;
    descriptor
        .parse(input)
        .map(|property| vec![property])
        .map_err(|_| PropertyError::UnsupportedValue)
}

#[cfg(test)]
#[path = "tests/parser/mod.rs"]
mod tests;

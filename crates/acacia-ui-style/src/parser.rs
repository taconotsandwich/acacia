use acacia_ui_api::UiStateId;
use cssparser::ToCss;
use cssparser::{
    AtRuleParser, BasicParseErrorKind, CowRcStr, DeclarationParser, ParseError, ParseErrorKind,
    Parser, ParserInput, QualifiedRuleParser, RuleBodyItemParser, SourceLocation, StyleSheetParser,
    Token,
};
use selectors::parser::{Component, ParseRelative, Selector};
use selectors::SelectorList;

use crate::keyframes::KeyframesRule;
use crate::media::container::{ContainerCondition, QueryContainers};
use crate::media::parse::{container_condition, media_condition};
use crate::media::{MediaCondition, MediaEnvironment};
use crate::property::*;
use crate::selector::{AcaciaSelector, PseudoClass, SelectorParser};
use crate::specified::{self, Declaration, SpecifiedOrigin};

pub(crate) mod advanced;
pub(crate) mod animation;
mod at_rule;
pub(crate) mod clip_path;
pub(crate) mod filter;
pub(crate) mod gradient;
mod keyframes;
pub(crate) mod shorthand;
pub(crate) mod transform;
pub(crate) mod values;

use advanced::*;
use animation::*;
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
        write!(
            f,
            " at line {}, column {}",
            self.location.line, self.location.column
        )?;
        if !self.snippet.is_empty() {
            write!(f, " (dropped `{}`)", self.snippet)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct StyleRule {
    pub selectors: SelectorList<AcaciaSelector>,
    pub declarations: Vec<Declaration>,
    /// The media condition the rule was written under, when it stands inside
    /// a `@media` block. A rule written outside one applies on every surface.
    pub condition: Option<MediaCondition>,
    /// The container conditions the rule was written under, outermost first,
    /// one per `@container` block it stands inside. All of them have to hold.
    pub containers: Vec<ContainerCondition>,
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
    pub fn applies_to(&self, containers: &dyn QueryContainers, element: u32) -> bool {
        self.containers
            .iter()
            .all(|condition| condition.matches(containers, element))
    }

    /// Each selector this rule carries, in canonical text and with the
    /// specificity the cascade orders by.
    ///
    /// Consumers that store rules outside this crate keep selectors in this
    /// form: the text round-trips through the same parser, and the
    /// specificity never has to be recomputed.
    pub fn canonical_selectors(&self) -> Vec<CanonicalSelector> {
        self.selectors
            .slice()
            .iter()
            .map(|selector| CanonicalSelector {
                text: selector.to_css_string(),
                specificity: selector.specificity(),
            })
            .collect()
    }

    /// The custom states this rule's selectors ask about, each named once.
    ///
    /// A `:state(name)` carries the identifier the name was interned under
    /// rather than the name, so a reader that wants names asks the store for
    /// them. Authoring is the caller: an inspector saying which states a
    /// document's rules key off reads them from the rules the engine parsed,
    /// so a state exists exactly when a rule asks about it and no second
    /// spelling of `:state()` is kept anywhere.
    pub fn custom_states(&self) -> Vec<UiStateId> {
        let mut states = Vec::new();
        for selector in self.selectors.slice() {
            collect_custom_states(selector, &mut states);
        }
        states
    }
}

/// Append every custom state `selector` asks about that is not already listed.
fn collect_custom_states(selector: &Selector<AcaciaSelector>, states: &mut Vec<UiStateId>) {
    for component in selector.iter_raw_match_order() {
        match component {
            Component::NonTSPseudoClass(PseudoClass::State(state)) => {
                if !states.contains(state) {
                    states.push(*state);
                }
            }
            // `:not()` is the one selector list this parser builds, and a
            // state written inside one is still a state the rule reads.
            Component::Negation(nested) => {
                for selector in nested.slice() {
                    collect_custom_states(selector, states);
                }
            }
            _ => {}
        }
    }
}

/// One selector of a rule, as text and specificity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanonicalSelector {
    /// The selector in canonical form.
    pub text: String,
    /// The specificity the cascade orders by.
    pub specificity: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Stylesheet {
    pub rules: Vec<StyleRule>,
    /// The `@keyframes` rules the sheet declares, in authored order. They head
    /// no style rules and match no element: an element runs one by naming it in
    /// `animation-name`.
    pub keyframes: Vec<KeyframesRule>,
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
    let mut input = ParserInput::new(css);
    let mut parser = Parser::new(&mut input);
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
                Err((err, slice)) => diagnostics.push(diagnostic_from(err, slice)),
            }
        }
    }
    // Declaration-level drops are collected inside `parse_block`; merge them and
    // present everything in source order.
    diagnostics.append(&mut rule_parser.diagnostics);
    diagnostics.sort_by_key(|d| (d.location.line, d.location.column));
    let keyframes = std::mem::take(&mut rule_parser.keyframes);
    (Stylesheet { rules, keyframes }, diagnostics)
}

pub fn parse_inline_style(style: &str) -> Vec<Declaration> {
    parse_inline_style_with_diagnostics(style).0
}

/// Rebuild a rule from a canonical selector, the media condition it was
/// written under, and declarations parsed earlier.
///
/// This is how a consumer that stored rules outside this crate — a compiled
/// document, say — gets them back: the selector text produced by
/// [`StyleRule::canonical_selectors`] and the condition text a
/// [`MediaCondition`] writes itself as both round-trip through the same
/// parser, and the declarations are carried across as they were parsed.
pub fn parse_style_rule(
    selector: &str,
    condition: Option<MediaCondition>,
    containers: Vec<ContainerCondition>,
    declarations: Vec<Declaration>,
) -> Result<StyleRule, StyleParseError> {
    let mut input = ParserInput::new(selector);
    let mut parser = Parser::new(&mut input);
    let selectors = SelectorList::parse(&SelectorParser, &mut parser, ParseRelative::No)
        .map_err(|error| StyleParseError::Parse(format!("{error:?}")))?;
    Ok(StyleRule {
        selectors,
        declarations,
        condition,
        containers,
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
fn whole_condition<T>(
    css: &str,
    condition: impl for<'i, 't> FnOnce(&mut Parser<'i, 't>) -> Result<T, ()>,
) -> Result<T, ()> {
    let mut input = ParserInput::new(css);
    let mut parser = Parser::new(&mut input);
    let value = condition(&mut parser)?;
    parser.is_exhausted().then_some(value).ok_or(())
}

/// Parse the declarations of an inline `style="…"` attribute, also returning a
/// diagnostic for each dropped declaration. The declaration list is identical
/// to what [`parse_inline_style`] produces.
pub fn parse_inline_style_with_diagnostics(style: &str) -> (Vec<Declaration>, Vec<CssDiagnostic>) {
    let mut input = ParserInput::new(style);
    let mut parser = Parser::new(&mut input);
    let mut decl_parser = PropertyParser;
    let iter = cssparser::RuleBodyParser::new(&mut parser, &mut decl_parser);
    let mut declarations = Vec::new();
    let mut diagnostics = Vec::new();
    for result in iter {
        match result {
            Ok(expanded) => declarations.extend(expanded),
            Err((err, slice)) => diagnostics.push(diagnostic_from(err, slice)),
        }
    }
    (declarations, diagnostics)
}

/// Build an author-facing diagnostic from a dropped rule/declaration: the
/// cssparser error (whose custom payload carries our classification) plus the
/// raw source slice that was dropped.
fn diagnostic_from(err: ParseError<'_, DropPayload>, snippet: &str) -> CssDiagnostic {
    let location = css_location(err.location);
    let (reason, property) = match err.kind {
        ParseErrorKind::Custom(DropPayload::UnknownProperty(name)) => {
            (CssDropReason::UnknownProperty, Some(name))
        }
        ParseErrorKind::Custom(DropPayload::UnsupportedValue(name)) => {
            (CssDropReason::UnsupportedValue, Some(name))
        }
        ParseErrorKind::Custom(DropPayload::UnsupportedSelector) => {
            (CssDropReason::UnsupportedSelector, None)
        }
        ParseErrorKind::Basic(BasicParseErrorKind::AtRuleInvalid(_))
        | ParseErrorKind::Basic(BasicParseErrorKind::AtRuleBodyInvalid) => {
            (CssDropReason::UnsupportedAtRule, None)
        }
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
pub(crate) fn parse_property_value(
    name: &str,
    css: &str,
) -> Result<Vec<CssProperty>, PropertyError> {
    let mut input = ParserInput::new(css);
    let mut parser = Parser::new(&mut input);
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
    let mut input = ParserInput::new(css);
    let mut parser = Parser::new(&mut input);
    let mut bang = None;
    loop {
        let start = parser.position();
        match parser.next() {
            Ok(Token::Delim('!')) => bang = Some(start.byte_index()),
            Ok(_) => {}
            Err(_) => break,
        }
    }
    let Some(bang) = bang else {
        return (css, false);
    };
    let mut tail_input = ParserInput::new(&css[bang..]);
    let mut tail = Parser::new(&mut tail_input);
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
}

type CssParseError<'i> = ParseError<'i, DropPayload>;

impl<'i> QualifiedRuleParser<'i> for TopLevelParser {
    type Prelude = SelectorList<AcaciaSelector>;
    type QualifiedRule = Vec<StyleRule>;
    type Error = DropPayload;

    fn parse_prelude<'t>(
        &mut self,
        input: &mut Parser<'i, 't>,
    ) -> Result<Self::Prelude, CssParseError<'i>> {
        SelectorList::parse(&SelectorParser, input, ParseRelative::No).map_err(|e| ParseError {
            kind: ParseErrorKind::Custom(DropPayload::UnsupportedSelector),
            location: e.location,
        })
    }

    fn parse_block<'t>(
        &mut self,
        prelude: Self::Prelude,
        _start: &cssparser::ParserState,
        input: &mut Parser<'i, 't>,
    ) -> Result<Self::QualifiedRule, CssParseError<'i>> {
        let mut decl_parser = PropertyParser;
        let mut declarations = Vec::new();
        let iter = cssparser::RuleBodyParser::new(input, &mut decl_parser);
        for result in iter {
            match result {
                Ok(expanded) => declarations.extend(expanded),
                Err((err, slice)) => self.diagnostics.push(diagnostic_from(err, slice)),
            }
        }
        Ok(vec![StyleRule {
            selectors: prelude,
            declarations,
            condition: None,
            containers: Vec::new(),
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

    fn parse_value<'t>(
        &mut self,
        name: CowRcStr<'i>,
        input: &mut Parser<'i, 't>,
        _declaration_start: &cssparser::ParserState,
    ) -> Result<Self::Declaration, CssParseError<'i>> {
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
                PropertyError::UnsupportedValue => {
                    DropPayload::UnsupportedValue(name.as_ref().to_owned())
                }
            };
            ParseError {
                kind: ParseErrorKind::Custom(payload),
                location: written_at,
            }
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
fn parse_property<'i, 't>(
    name: &str,
    input: &mut Parser<'i, 't>,
) -> Result<Vec<CssProperty>, PropertyError> {
    if let Some(expand) = shorthand::shorthand_expander(name) {
        return expand(input).map_err(|()| PropertyError::UnsupportedValue);
    }
    let descriptor = registry::descriptor_by_name(name).ok_or(PropertyError::Unknown)?;
    descriptor
        .parse(input)
        .map(|property| vec![property])
        .map_err(|()| PropertyError::UnsupportedValue)
}

#[cfg(test)]
#[path = "tests/parser/mod.rs"]
mod tests;

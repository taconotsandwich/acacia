use cssparser::{
    AtRuleParser, BasicParseErrorKind, CowRcStr, DeclarationParser, ParseError, ParseErrorKind,
    Parser, ParserInput, QualifiedRuleParser, RuleBodyItemParser, SourceLocation, StyleSheetParser,
    Token,
};
use selectors::parser::ParseRelative;
use selectors::SelectorList;

use crate::property::*;
use crate::selector::{AcaciaSelector, SelectorParser};

mod advanced;
pub(crate) mod shorthand;
mod values;

use advanced::*;
use shorthand::*;
use values::*;

#[derive(Debug, Clone, thiserror::Error)]
pub enum StyleParseError {
    #[error("failed to parse stylesheet: {0}")]
    Parse(String),
}

/// A 1-based source position within a stylesheet, for author-facing
/// diagnostics. Columns are counted in UTF-16 code units, matching the
/// underlying CSS tokenizer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
}

#[derive(Debug, Clone, PartialEq)]
pub struct Declaration {
    pub property: CssProperty,
    pub important: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Stylesheet {
    pub rules: Vec<StyleRule>,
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
                Ok(rule) => rules.push(rule),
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
    (Stylesheet { rules }, diagnostics)
}

pub fn parse_inline_style(style: &str) -> Vec<Declaration> {
    parse_inline_style_with_diagnostics(style).0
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

/// Parse one `name: value` declaration into canonical longhands. A shorthand
/// expands into every longhand it sets, in the order the cascade must apply
/// them; an unknown name or unparseable value yields no declarations.
pub fn parse_inline_declaration(name: &str, value: &str) -> Vec<Declaration> {
    let mut input = ParserInput::new(value);
    let mut parser = Parser::new(&mut input);
    let Ok(properties) = parse_property(name, &mut parser) else {
        return Vec::new();
    };
    let important = parser.try_parse(cssparser::parse_important).is_ok();
    properties
        .into_iter()
        .map(|property| Declaration {
            property,
            important,
        })
        .collect()
}

/// Classification the property parser returns so a dropped declaration can be
/// reported precisely.
enum PropertyError {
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
}

type CssParseError<'i> = ParseError<'i, DropPayload>;

impl<'i> AtRuleParser<'i> for TopLevelParser {
    type Prelude = ();
    type AtRule = StyleRule;
    type Error = DropPayload;
}

impl<'i> QualifiedRuleParser<'i> for TopLevelParser {
    type Prelude = SelectorList<AcaciaSelector>;
    type QualifiedRule = StyleRule;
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
        Ok(StyleRule {
            selectors: prelude,
            declarations,
        })
    }
}

impl<'i> DeclarationParser<'i> for TopLevelParser {
    type Declaration = StyleRule;
    type Error = DropPayload;
}

impl<'i> RuleBodyItemParser<'i, StyleRule, DropPayload> for TopLevelParser {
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
        let properties = parse_property(&name, input).map_err(|e| {
            let payload = match e {
                PropertyError::Unknown => DropPayload::UnknownProperty(name.as_ref().to_owned()),
                PropertyError::UnsupportedValue => {
                    DropPayload::UnsupportedValue(name.as_ref().to_owned())
                }
            };
            ParseError {
                kind: ParseErrorKind::Custom(payload),
                location: input.current_source_location(),
            }
        })?;
        let important = input.try_parse(cssparser::parse_important).is_ok();
        Ok(properties
            .into_iter()
            .map(|property| Declaration {
                property,
                important,
            })
            .collect())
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
    // Known-property value parsing keeps the unit error type; the caller
    // classifies unknown names vs unparseable values.
    let parsed: Result<CssProperty, ()> = match name {
        "display" => parse_display(input).map(CssProperty::Display),
        "flex-direction" => parse_flex_direction(input).map(CssProperty::FlexDirection),
        "justify-content" => parse_justify_content(input).map(CssProperty::JustifyContent),
        "align-items" => parse_align_items(input).map(CssProperty::AlignItems),
        "align-self" => parse_align_self(input).map(CssProperty::AlignSelf),
        "flex-grow" => parse_number(input).map(CssProperty::FlexGrow),
        "flex-shrink" => parse_number(input).map(CssProperty::FlexShrink),
        "flex-basis" => parse_length_percentage_auto(input).map(CssProperty::FlexBasis),
        "flex-wrap" => parse_flex_wrap(input).map(CssProperty::FlexWrap),
        "gap" => parse_length_percentage(input).map(CssProperty::Gap),

        "width" => parse_length_percentage_auto(input).map(CssProperty::Width),
        "height" => parse_length_percentage_auto(input).map(CssProperty::Height),
        "min-width" => parse_length_percentage_auto(input).map(CssProperty::MinWidth),
        "max-width" => parse_length_percentage_auto(input).map(CssProperty::MaxWidth),
        "min-height" => parse_length_percentage_auto(input).map(CssProperty::MinHeight),
        "max-height" => parse_length_percentage_auto(input).map(CssProperty::MaxHeight),

        "margin-top" => parse_length_percentage_auto(input).map(CssProperty::MarginTop),
        "margin-right" => parse_length_percentage_auto(input).map(CssProperty::MarginRight),
        "margin-bottom" => parse_length_percentage_auto(input).map(CssProperty::MarginBottom),
        "margin-left" => parse_length_percentage_auto(input).map(CssProperty::MarginLeft),

        "padding-top" => parse_length_percentage(input).map(CssProperty::PaddingTop),
        "padding-right" => parse_length_percentage(input).map(CssProperty::PaddingRight),
        "padding-bottom" => parse_length_percentage(input).map(CssProperty::PaddingBottom),
        "padding-left" => parse_length_percentage(input).map(CssProperty::PaddingLeft),

        "border-top-width" => parse_length_percentage(input).map(CssProperty::BorderTopWidth),
        "border-right-width" => parse_length_percentage(input).map(CssProperty::BorderRightWidth),
        "border-bottom-width" => parse_length_percentage(input).map(CssProperty::BorderBottomWidth),
        "border-left-width" => parse_length_percentage(input).map(CssProperty::BorderLeftWidth),

        "color" => parse_color(input).map(CssProperty::Color),
        "background-color" => parse_color(input).map(CssProperty::BackgroundColor),

        "border-top-color" => parse_color(input).map(CssProperty::BorderTopColor),
        "border-right-color" => parse_color(input).map(CssProperty::BorderRightColor),
        "border-bottom-color" => parse_color(input).map(CssProperty::BorderBottomColor),
        "border-left-color" => parse_color(input).map(CssProperty::BorderLeftColor),

        "border-top-left-radius" => {
            parse_length_percentage(input).map(CssProperty::BorderTopLeftRadius)
        }
        "border-top-right-radius" => {
            parse_length_percentage(input).map(CssProperty::BorderTopRightRadius)
        }
        "border-bottom-right-radius" => {
            parse_length_percentage(input).map(CssProperty::BorderBottomRightRadius)
        }
        "border-bottom-left-radius" => {
            parse_length_percentage(input).map(CssProperty::BorderBottomLeftRadius)
        }

        "opacity" => parse_number(input).map(CssProperty::Opacity),
        "font-family" => parse_font_family(input).map(CssProperty::FontFamily),
        "font-size" => parse_length_percentage(input).map(CssProperty::FontSize),
        "font-weight" => parse_font_weight(input).map(CssProperty::FontWeight),
        "line-height" => parse_line_height(input).map(CssProperty::LineHeight),
        "text-align" => parse_text_align(input).map(CssProperty::TextAlign),
        "overflow" => parse_overflow(input).map(CssProperty::Overflow),
        "pointer-events" => parse_pointer_events(input).map(CssProperty::PointerEvents),
        "visibility" => parse_visibility(input).map(CssProperty::Visibility),
        "cursor" => parse_cursor(input).map(CssProperty::Cursor),

        "grid-template-columns" => parse_track_list(input).map(CssProperty::GridTemplateColumns),
        "grid-template-rows" => parse_track_list(input).map(CssProperty::GridTemplateRows),
        "grid-column" => parse_grid_line(input).map(CssProperty::GridColumn),
        "grid-row" => parse_grid_line(input).map(CssProperty::GridRow),

        "position" => parse_position(input).map(CssProperty::Position),
        "z-index" => parse_z_index(input).map(CssProperty::ZIndex),
        "top" => parse_length_percentage_auto(input).map(CssProperty::Top),
        "right" => parse_length_percentage_auto(input).map(CssProperty::Right),
        "bottom" => parse_length_percentage_auto(input).map(CssProperty::Bottom),
        "left" => parse_length_percentage_auto(input).map(CssProperty::Left),

        "transition" => parse_transition(input).map(CssProperty::Transition),
        "background-image" => parse_background_image(input).map(CssProperty::BackgroundImage),
        "background-size" => parse_background_size(input).map(CssProperty::BackgroundSize),
        "background-position" => {
            parse_background_position(input).map(CssProperty::BackgroundPosition)
        }
        "background-repeat" => parse_background_repeat(input).map(CssProperty::BackgroundRepeat),
        "box-shadow" => parse_box_shadow(input).map(CssProperty::BoxShadow),

        "border-image-source" => parse_background_image(input).map(CssProperty::BorderImageSource),
        "border-image-slice" => {
            parse_border_image_slice(input).map(|(s, f)| CssProperty::BorderImageSlice(s, f))
        }
        "border-image-width" => parse_border_image_width(input).map(CssProperty::BorderImageWidth),
        "border-image-repeat" => {
            parse_border_image_repeat(input).map(|()| CssProperty::BorderImageRepeat)
        }

        _ => return Err(PropertyError::Unknown),
    };
    parsed
        .map(|property| vec![property])
        .map_err(|()| PropertyError::UnsupportedValue)
}

#[cfg(test)]
#[path = "tests/parser/mod.rs"]
mod tests;

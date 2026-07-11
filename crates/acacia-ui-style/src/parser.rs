use cssparser::{
    AtRuleParser, BasicParseErrorKind, CowRcStr, DeclarationParser, ParseError, ParseErrorKind,
    Parser, ParserInput, QualifiedRuleParser, RuleBodyItemParser, SourceLocation, StyleSheetParser,
    Token,
};
use selectors::parser::ParseRelative;
use selectors::SelectorList;

use crate::property::*;
use crate::selector::{AcaciaSelector, SelectorParser};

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
            Ok(decl) => declarations.push(decl),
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

pub fn parse_inline_declaration(name: &str, value: &str) -> Option<Declaration> {
    let mut input = ParserInput::new(value);
    let mut parser = Parser::new(&mut input);
    let property = parse_property(name, &mut parser).ok()?;
    let important = parser.try_parse(cssparser::parse_important).is_ok();
    Some(Declaration {
        property,
        important,
    })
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
                Ok(decl) => declarations.push(decl),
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
    type AtRule = Declaration;
    type Error = DropPayload;
}

impl<'i> QualifiedRuleParser<'i> for PropertyParser {
    type Prelude = ();
    type QualifiedRule = Declaration;
    type Error = DropPayload;
}

impl<'i> DeclarationParser<'i> for PropertyParser {
    type Declaration = Declaration;
    type Error = DropPayload;

    fn parse_value<'t>(
        &mut self,
        name: CowRcStr<'i>,
        input: &mut Parser<'i, 't>,
    ) -> Result<Self::Declaration, CssParseError<'i>> {
        let property = parse_property(&name, input).map_err(|e| {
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
        Ok(Declaration {
            property,
            important,
        })
    }
}

impl<'i> RuleBodyItemParser<'i, Declaration, DropPayload> for PropertyParser {
    fn parse_qualified(&self) -> bool {
        false
    }
    fn parse_declarations(&self) -> bool {
        true
    }
}

fn parse_property<'i, 't>(
    name: &str,
    input: &mut Parser<'i, 't>,
) -> Result<CssProperty, PropertyError> {
    // Known-property value parsing keeps the unit error type; the caller
    // classifies unknown names vs unparseable values.
    let parsed: Result<CssProperty, ()> = match name {
        "display" => parse_display(input).map(CssProperty::Display),
        "flex-direction" => parse_flex_direction(input).map(CssProperty::FlexDirection),
        "justify-content" => parse_justify_content(input).map(CssProperty::JustifyContent),
        "align-items" => parse_align_items(input).map(CssProperty::AlignItems),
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

        "margin" => parse_margin_shorthand(input),
        "margin-top" => parse_length_percentage_auto(input).map(CssProperty::MarginTop),
        "margin-right" => parse_length_percentage_auto(input).map(CssProperty::MarginRight),
        "margin-bottom" => parse_length_percentage_auto(input).map(CssProperty::MarginBottom),
        "margin-left" => parse_length_percentage_auto(input).map(CssProperty::MarginLeft),

        "padding" => parse_padding_shorthand(input),
        "padding-top" => parse_length_percentage(input).map(CssProperty::PaddingTop),
        "padding-right" => parse_length_percentage(input).map(CssProperty::PaddingRight),
        "padding-bottom" => parse_length_percentage(input).map(CssProperty::PaddingBottom),
        "padding-left" => parse_length_percentage(input).map(CssProperty::PaddingLeft),

        "border-width" => parse_border_width_shorthand(input),
        "border-top-width" => parse_length_percentage(input).map(CssProperty::BorderTopWidth),
        "border-right-width" => parse_length_percentage(input).map(CssProperty::BorderRightWidth),
        "border-bottom-width" => parse_length_percentage(input).map(CssProperty::BorderBottomWidth),
        "border-left-width" => parse_length_percentage(input).map(CssProperty::BorderLeftWidth),

        "color" => parse_color(input).map(CssProperty::Color),
        "background-color" => parse_color(input).map(CssProperty::BackgroundColor),

        "border-color" => parse_border_color_shorthand(input),
        "border-top-color" => parse_color(input).map(CssProperty::BorderTopColor),
        "border-right-color" => parse_color(input).map(CssProperty::BorderRightColor),
        "border-bottom-color" => parse_color(input).map(CssProperty::BorderBottomColor),
        "border-left-color" => parse_color(input).map(CssProperty::BorderLeftColor),

        "border-radius" => parse_border_radius_shorthand(input),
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
        "line-height" => parse_number(input).map(CssProperty::LineHeight),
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
        "top" => parse_length_percentage_auto(input).map(CssProperty::Top),
        "right" => parse_length_percentage_auto(input).map(CssProperty::Right),
        "bottom" => parse_length_percentage_auto(input).map(CssProperty::Bottom),
        "left" => parse_length_percentage_auto(input).map(CssProperty::Left),

        "transition" => parse_transition(input).map(CssProperty::Transition),
        "background-image" => parse_background_image(input).map(CssProperty::BackgroundImage),
        "box-shadow" => parse_box_shadow(input).map(CssProperty::BoxShadow),

        "border-image" => parse_border_image_shorthand(input).map(CssProperty::BorderImage),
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
    parsed.map_err(|()| PropertyError::UnsupportedValue)
}

fn parse_number<'i, 't>(input: &mut Parser<'i, 't>) -> Result<f32, ()> {
    input.expect_number().map_err(|_| ())
}

fn parse_length_percentage_auto<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<LengthPercentageAuto, ()> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(LengthPercentageAuto::Auto);
    }
    match parse_length_percentage(input)? {
        LengthPercentage::Px(v) => Ok(LengthPercentageAuto::Px(v)),
        LengthPercentage::Percent(v) => Ok(LengthPercentageAuto::Percent(v)),
    }
}

fn parse_length_percentage<'i, 't>(input: &mut Parser<'i, 't>) -> Result<LengthPercentage, ()> {
    if let Ok(pct) = input.try_parse(|i| i.expect_percentage()) {
        return Ok(LengthPercentage::Percent(pct * 100.0));
    }
    let token = input.next().map_err(|_| ())?;
    match *token {
        Token::Dimension {
            value, ref unit, ..
        } if unit.eq_ignore_ascii_case("px") => Ok(LengthPercentage::Px(value)),
        Token::Number { value: 0.0, .. } => Ok(LengthPercentage::Px(0.0)),
        _ => Err(()),
    }
}

fn parse_display<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Display, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.as_ref() {
        "flex" => Ok(Display::Flex),
        "grid" => Ok(Display::Grid),
        "block" => Ok(Display::Block),
        "none" => Ok(Display::None),
        _ => Err(()),
    }
}

fn parse_flex_direction<'i, 't>(input: &mut Parser<'i, 't>) -> Result<FlexDirection, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.as_ref() {
        "row" => Ok(FlexDirection::Row),
        "column" => Ok(FlexDirection::Column),
        "row-reverse" => Ok(FlexDirection::RowReverse),
        "column-reverse" => Ok(FlexDirection::ColumnReverse),
        _ => Err(()),
    }
}

fn parse_justify_content<'i, 't>(input: &mut Parser<'i, 't>) -> Result<JustifyContent, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.as_ref() {
        "flex-start" => Ok(JustifyContent::FlexStart),
        "flex-end" => Ok(JustifyContent::FlexEnd),
        "center" => Ok(JustifyContent::Center),
        "space-between" => Ok(JustifyContent::SpaceBetween),
        "space-around" => Ok(JustifyContent::SpaceAround),
        "space-evenly" => Ok(JustifyContent::SpaceEvenly),
        _ => Err(()),
    }
}

fn parse_align_items<'i, 't>(input: &mut Parser<'i, 't>) -> Result<AlignItems, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.as_ref() {
        "flex-start" => Ok(AlignItems::FlexStart),
        "flex-end" => Ok(AlignItems::FlexEnd),
        "center" => Ok(AlignItems::Center),
        "stretch" => Ok(AlignItems::Stretch),
        "baseline" => Ok(AlignItems::Baseline),
        _ => Err(()),
    }
}

fn parse_flex_wrap<'i, 't>(input: &mut Parser<'i, 't>) -> Result<FlexWrap, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.as_ref() {
        "nowrap" => Ok(FlexWrap::NoWrap),
        "wrap" => Ok(FlexWrap::Wrap),
        "wrap-reverse" => Ok(FlexWrap::WrapReverse),
        _ => Err(()),
    }
}

fn parse_text_align<'i, 't>(input: &mut Parser<'i, 't>) -> Result<TextAlign, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.as_ref() {
        "left" => Ok(TextAlign::Left),
        "center" => Ok(TextAlign::Center),
        "right" => Ok(TextAlign::Right),
        "justify" => Ok(TextAlign::Justify),
        _ => Err(()),
    }
}

fn parse_overflow<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Overflow, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.as_ref() {
        "visible" => Ok(Overflow::Visible),
        "hidden" => Ok(Overflow::Hidden),
        "scroll" => Ok(Overflow::Scroll),
        _ => Err(()),
    }
}

fn parse_pointer_events<'i, 't>(input: &mut Parser<'i, 't>) -> Result<PointerEvents, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.as_ref() {
        "auto" => Ok(PointerEvents::Auto),
        "none" => Ok(PointerEvents::None),
        _ => Err(()),
    }
}

fn parse_visibility<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Visibility, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.as_ref() {
        "visible" => Ok(Visibility::Visible),
        "hidden" => Ok(Visibility::Hidden),
        _ => Err(()),
    }
}

fn parse_cursor<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Cursor, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.as_ref() {
        "default" => Ok(Cursor::Default),
        "pointer" => Ok(Cursor::Pointer),
        "text" => Ok(Cursor::Text),
        "grab" => Ok(Cursor::Grab),
        "grabbing" => Ok(Cursor::Grabbing),
        "not-allowed" => Ok(Cursor::NotAllowed),
        "none" => Ok(Cursor::CursorNone),
        _ => Err(()),
    }
}

fn parse_position<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Position, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.as_ref() {
        "static" => Ok(Position::Static),
        "relative" => Ok(Position::Relative),
        "absolute" => Ok(Position::Absolute),
        _ => Err(()),
    }
}

fn parse_color<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Color, ()> {
    let token = input.next().map_err(|_| ())?;
    match token {
        Token::Hash(ref value) | Token::IDHash(ref value) => {
            let (r, g, b, a) =
                cssparser::color::parse_hash_color(value.as_bytes()).map_err(|_| ())?;
            Ok(Color {
                r: f32::from(r) / 255.0,
                g: f32::from(g) / 255.0,
                b: f32::from(b) / 255.0,
                a,
            })
        }
        Token::Ident(ref name) => {
            if name.eq_ignore_ascii_case("transparent") {
                return Ok(Color::TRANSPARENT);
            }
            let (r, g, b) = cssparser::color::parse_named_color(name).map_err(|_| ())?;
            Ok(Color {
                r: f32::from(r) / 255.0,
                g: f32::from(g) / 255.0,
                b: f32::from(b) / 255.0,
                a: 1.0,
            })
        }
        Token::Function(ref name)
            if name.eq_ignore_ascii_case("rgb") || name.eq_ignore_ascii_case("rgba") =>
        {
            input
                .parse_nested_block(|input| {
                    let r = input.expect_number()?;
                    input.try_parse(|i| i.expect_comma()).ok();
                    let g = input.expect_number()?;
                    input.try_parse(|i| i.expect_comma()).ok();
                    let b = input.expect_number()?;
                    let a = if input.try_parse(|i| i.expect_comma()).is_ok()
                        || input.try_parse(|i| i.expect_delim('/').map(|_| ())).is_ok()
                    {
                        input.expect_number().unwrap_or(1.0)
                    } else {
                        1.0
                    };
                    Ok(Color {
                        r: r / 255.0,
                        g: g / 255.0,
                        b: b / 255.0,
                        a,
                    })
                })
                .map_err(|_: ParseError<'i, ()>| ())
        }
        Token::Function(ref name)
            if name.eq_ignore_ascii_case("hsl") || name.eq_ignore_ascii_case("hsla") =>
        {
            input
                .parse_nested_block(|input| {
                    let h = input.expect_number()?;
                    input.try_parse(|i| i.expect_comma()).ok();
                    let s = input.expect_percentage()?;
                    input.try_parse(|i| i.expect_comma()).ok();
                    let l = input.expect_percentage()?;
                    let a = if input.try_parse(|i| i.expect_comma()).is_ok()
                        || input.try_parse(|i| i.expect_delim('/').map(|_| ())).is_ok()
                    {
                        input.expect_number().unwrap_or(1.0)
                    } else {
                        1.0
                    };
                    let (r, g, b) = hsl_to_rgb(h, s, l);
                    Ok(Color { r, g, b, a })
                })
                .map_err(|_: ParseError<'i, ()>| ())
        }
        _ => Err(()),
    }
}

/// Convert HSL to RGB.
///
/// * `h` - hue in degrees (0-360)
/// * `s` - saturation as a unit value (0.0-1.0, from `expect_percentage`)
/// * `l` - lightness as a unit value (0.0-1.0, from `expect_percentage`)
///
/// Returns (r, g, b) each in 0.0-1.0.
fn hsl_to_rgb(h: f32, s: f32, l: f32) -> (f32, f32, f32) {
    let h = ((h % 360.0) + 360.0) % 360.0;
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;

    let (r1, g1, b1) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };

    (r1 + m, g1 + m, b1 + m)
}

fn parse_font_family<'i, 't>(input: &mut Parser<'i, 't>) -> Result<String, ()> {
    let mut families = Vec::new();

    loop {
        families.push(parse_single_font_family(input)?);
        if input.try_parse(|i| i.expect_comma()).is_err() {
            break;
        }
    }

    if families.is_empty() {
        Err(())
    } else {
        Ok(families.join(","))
    }
}

fn parse_single_font_family<'i, 't>(input: &mut Parser<'i, 't>) -> Result<String, ()> {
    if let Ok(s) = input.try_parse(|i| i.expect_string_cloned()) {
        return Ok(s.as_ref().to_owned());
    }

    let first = input.expect_ident_cloned().map_err(|_| ())?;
    let mut parts = vec![first.as_ref().to_owned()];
    while let Ok(ident) = input.try_parse(|i| i.expect_ident_cloned()) {
        parts.push(ident.as_ref().to_owned());
    }
    Ok(parts.join(" "))
}

fn parse_font_weight<'i, 't>(input: &mut Parser<'i, 't>) -> Result<u16, ()> {
    if let Ok(ident) = input.try_parse(|i| i.expect_ident_cloned()) {
        return match ident.as_ref() {
            "normal" => Ok(400),
            "bold" => Ok(700),
            _ => Err(()),
        };
    }
    let n = input.expect_number().map_err(|_| ())?;
    if !(1.0..=1000.0).contains(&n) {
        return Err(());
    }
    Ok(n as u16)
}

fn parse_track_list<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Vec<TrackSize>, ()> {
    let mut tracks = Vec::new();
    loop {
        let result = input.try_parse(|i| {
            let token = i.next().map_err(|_| ())?;
            match *token {
                Token::Dimension {
                    value, ref unit, ..
                } => {
                    if unit.eq_ignore_ascii_case("px") {
                        Ok(TrackSize::Px(value))
                    } else if unit.eq_ignore_ascii_case("fr") {
                        Ok(TrackSize::Fr(value))
                    } else {
                        Err(())
                    }
                }
                Token::Percentage { unit_value, .. } => Ok(TrackSize::Percent(unit_value * 100.0)),
                Token::Ident(ref name) => match name.as_ref() {
                    "auto" => Ok(TrackSize::Auto),
                    "min-content" => Ok(TrackSize::MinContent),
                    "max-content" => Ok(TrackSize::MaxContent),
                    _ => Err(()),
                },
                _ => Err(()),
            }
        });
        match result {
            Ok(track) => tracks.push(track),
            Err(()) => break,
        }
    }
    if tracks.is_empty() {
        Err(())
    } else {
        Ok(tracks)
    }
}

fn parse_grid_line<'i, 't>(input: &mut Parser<'i, 't>) -> Result<GridLine, ()> {
    let start = parse_grid_line_value(input)?;
    let end = if input.try_parse(|i| i.expect_delim('/')).is_ok() {
        parse_grid_line_value(input)?
    } else {
        start + 1
    };
    Ok(GridLine { start, end })
}

fn parse_grid_line_value<'i, 't>(input: &mut Parser<'i, 't>) -> Result<i16, ()> {
    let n = input.expect_number().map_err(|_| ())?;
    Ok(n as i16)
}

fn parse_timing_function<'i, 't>(input: &mut Parser<'i, 't>) -> Result<TimingFunction, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    match ident.as_ref() {
        "ease" => Ok(TimingFunction::Ease),
        "linear" => Ok(TimingFunction::Linear),
        "ease-in" => Ok(TimingFunction::EaseIn),
        "ease-out" => Ok(TimingFunction::EaseOut),
        "ease-in-out" => Ok(TimingFunction::EaseInOut),
        _ => Err(()),
    }
}

fn parse_transition<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Vec<Transition>, ()> {
    let mut transitions = Vec::new();
    loop {
        let property = input.expect_ident().map_err(|_| ())?.as_ref().to_owned();
        let duration_secs = parse_duration(input)?;
        let timing_function = input
            .try_parse(parse_timing_function)
            .unwrap_or(TimingFunction::Ease);
        transitions.push(Transition {
            property,
            duration_secs,
            timing_function,
        });
        if input.try_parse(|i| i.expect_comma()).is_err() {
            break;
        }
    }
    if transitions.is_empty() {
        Err(())
    } else {
        Ok(transitions)
    }
}

fn parse_duration<'i, 't>(input: &mut Parser<'i, 't>) -> Result<f32, ()> {
    let token = input.next().map_err(|_| ())?;
    match *token {
        Token::Dimension {
            value, ref unit, ..
        } => {
            if unit.eq_ignore_ascii_case("s") {
                Ok(value)
            } else if unit.eq_ignore_ascii_case("ms") {
                Ok(value / 1000.0)
            } else {
                Err(())
            }
        }
        _ => Err(()),
    }
}

fn parse_background_image<'i, 't>(input: &mut Parser<'i, 't>) -> Result<String, ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(String::new());
    }
    if let Ok(url) = input.try_parse(|i| i.expect_url_or_string()) {
        return Ok(url.as_ref().to_owned());
    }
    input.expect_function_matching("url").map_err(|_| ())?;
    input
        .parse_nested_block(|inner| {
            inner
                .expect_url_or_string()
                .map(|u| u.as_ref().to_owned())
                .map_err(|e| e.into())
        })
        .map_err(|_: ParseError<'i, ()>| ())
}

fn parse_box_shadow<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Vec<BoxShadow>, ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(Vec::new());
    }
    let mut shadows = Vec::new();
    loop {
        let shadow = parse_single_box_shadow(input)?;
        shadows.push(shadow);
        if input.try_parse(|i| i.expect_comma()).is_err() {
            break;
        }
    }
    Ok(shadows)
}

fn parse_single_box_shadow<'i, 't>(input: &mut Parser<'i, 't>) -> Result<BoxShadow, ()> {
    let inset = input
        .try_parse(|i| i.expect_ident_matching("inset"))
        .is_ok();

    let offset_x = parse_px_value(input)?;
    let offset_y = parse_px_value(input)?;
    let blur_radius = input.try_parse(parse_px_value).unwrap_or(0.0);
    let spread_radius = input.try_parse(parse_px_value).unwrap_or(0.0);
    let color = input.try_parse(parse_color).unwrap_or(Color::BLACK);

    Ok(BoxShadow {
        offset_x,
        offset_y,
        blur_radius,
        spread_radius,
        color,
        inset,
    })
}

fn parse_px_value<'i, 't>(input: &mut Parser<'i, 't>) -> Result<f32, ()> {
    let token = input.next().map_err(|_| ())?;
    match *token {
        Token::Dimension {
            value, ref unit, ..
        } if unit.eq_ignore_ascii_case("px") => Ok(value),
        Token::Number { value: 0.0, .. } => Ok(0.0),
        _ => Err(()),
    }
}

fn parse_margin_shorthand<'i, 't>(input: &mut Parser<'i, 't>) -> Result<CssProperty, ()> {
    let values = parse_shorthand_lpa(input)?;
    let (t, r, b, l) = expand_four(values)?;
    Ok(CssProperty::Margin(t, r, b, l))
}

fn parse_padding_shorthand<'i, 't>(input: &mut Parser<'i, 't>) -> Result<CssProperty, ()> {
    let values = parse_shorthand_lp(input)?;
    let (t, r, b, l) = expand_four(values)?;
    Ok(CssProperty::Padding(t, r, b, l))
}

fn parse_border_width_shorthand<'i, 't>(input: &mut Parser<'i, 't>) -> Result<CssProperty, ()> {
    let values = parse_shorthand_lp(input)?;
    let (t, r, b, l) = expand_four(values)?;
    Ok(CssProperty::BorderWidth(t, r, b, l))
}

fn parse_border_radius_shorthand<'i, 't>(input: &mut Parser<'i, 't>) -> Result<CssProperty, ()> {
    let values = parse_shorthand_lp(input)?;
    let (t, r, b, l) = expand_four(values)?;
    Ok(CssProperty::BorderRadius(t, r, b, l))
}

fn parse_border_color_shorthand<'i, 't>(input: &mut Parser<'i, 't>) -> Result<CssProperty, ()> {
    let mut values = Vec::with_capacity(4);
    for _ in 0..4 {
        match input.try_parse(parse_color) {
            Ok(v) => values.push(v),
            Err(()) => break,
        }
    }
    if values.is_empty() {
        return Err(());
    }
    let (t, r, b, l) = expand_four(values)?;
    Ok(CssProperty::BorderColor(t, r, b, l))
}

// ---------------------------------------------------------------------------
// border-image (nine-slice)
// ---------------------------------------------------------------------------

fn parse_border_image_slice_value<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<BorderImageSliceValue, ()> {
    if let Ok(pct) = input.try_parse(|i| i.expect_percentage()) {
        return Ok(BorderImageSliceValue::Percent(pct * 100.0));
    }
    let n = input.expect_number().map_err(|_| ())?;
    Ok(BorderImageSliceValue::Number(n))
}

fn sides_from_four<T>((t, r, b, l): (T, T, T, T)) -> Sides<T> {
    Sides {
        top: t,
        right: r,
        bottom: b,
        left: l,
    }
}

/// `border-image-slice`: 1-4 numbers/percentages plus an optional `fill` keyword
/// (which may appear before or after the values).
fn parse_border_image_slice<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<(Sides<BorderImageSliceValue>, bool), ()> {
    let mut fill = input.try_parse(|i| i.expect_ident_matching("fill")).is_ok();
    let mut values = Vec::with_capacity(4);
    for _ in 0..4 {
        match input.try_parse(parse_border_image_slice_value) {
            Ok(v) => values.push(v),
            Err(()) => break,
        }
    }
    if !fill {
        fill = input.try_parse(|i| i.expect_ident_matching("fill")).is_ok();
    }
    if values.is_empty() {
        return Err(());
    }
    Ok((sides_from_four(expand_four(values)?), fill))
}

fn parse_border_image_width_value<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<BorderImageWidthValue, ()> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(BorderImageWidthValue::Auto);
    }
    let token = input.next().map_err(|_| ())?;
    match *token {
        Token::Dimension {
            value, ref unit, ..
        } if unit.eq_ignore_ascii_case("px") => Ok(BorderImageWidthValue::Px(value)),
        Token::Number { value, .. } => Ok(BorderImageWidthValue::Number(value)),
        _ => Err(()),
    }
}

/// `border-image-width`: 1-4 of `<length-px> | <number> | auto`. Percentages are
/// not honored in v1.
fn parse_border_image_width<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<Sides<BorderImageWidthValue>, ()> {
    let mut values = Vec::with_capacity(4);
    for _ in 0..4 {
        match input.try_parse(parse_border_image_width_value) {
            Ok(v) => values.push(v),
            Err(()) => break,
        }
    }
    if values.is_empty() {
        return Err(());
    }
    Ok(sides_from_four(expand_four(values)?))
}

/// `border-image-repeat`: accepted for authoring compatibility (1-2 keywords),
/// but only stretch is honored, so nothing is stored.
fn parse_border_image_repeat<'i, 't>(input: &mut Parser<'i, 't>) -> Result<(), ()> {
    let mut count = 0;
    for _ in 0..2 {
        let parsed = input.try_parse(|i| {
            let ident = i.expect_ident().map_err(|_| ())?;
            match ident.as_ref() {
                "stretch" | "repeat" | "round" | "space" => Ok(()),
                _ => Err(()),
            }
        });
        if parsed.is_ok() {
            count += 1;
        } else {
            break;
        }
    }
    if count == 0 {
        Err(())
    } else {
        Ok(())
    }
}

/// `border-image-outset`: parsed and ignored (v1 has no outset).
fn parse_border_image_outset_ignore<'i, 't>(input: &mut Parser<'i, 't>) -> Result<(), ()> {
    let mut count = 0;
    for _ in 0..4 {
        let ok = input
            .try_parse(|i| {
                let t = i.next().map_err(|_| ())?;
                match *t {
                    Token::Dimension { ref unit, .. } if unit.eq_ignore_ascii_case("px") => Ok(()),
                    Token::Number { .. } => Ok(()),
                    _ => Err(()),
                }
            })
            .is_ok();
        if ok {
            count += 1;
        } else {
            break;
        }
    }
    if count == 0 {
        Err(())
    } else {
        Ok(())
    }
}

/// The slice component of the `border-image` shorthand, plus an optional
/// `/ <width> [/ <outset>]` tail. The outset is parsed and discarded.
#[allow(clippy::type_complexity)]
fn parse_border_image_slice_group<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<
    (
        (Sides<BorderImageSliceValue>, bool),
        Option<Sides<BorderImageWidthValue>>,
    ),
    (),
> {
    let slice = parse_border_image_slice(input)?;
    let mut width = None;
    if input.try_parse(|i| i.expect_delim('/')).is_ok() {
        width = input.try_parse(parse_border_image_width).ok();
        if input.try_parse(|i| i.expect_delim('/')).is_ok() {
            let _ = input.try_parse(parse_border_image_outset_ignore);
        }
    }
    Ok((slice, width))
}

/// `border-image` shorthand: `<source> || <slice> [ / <width> [ / <outset> ] ] ||
/// <repeat>`, components in any order. Unspecified sub-properties reset to their
/// initial values, per CSS shorthand semantics.
fn parse_border_image_shorthand<'i, 't>(input: &mut Parser<'i, 't>) -> Result<BorderImage, ()> {
    let mut source: Option<String> = None;
    let mut slice: Option<(Sides<BorderImageSliceValue>, bool)> = None;
    let mut width: Option<Sides<BorderImageWidthValue>> = None;
    let mut saw_repeat = false;

    let mut progressed = true;
    while progressed {
        progressed = false;
        if source.is_none() {
            if let Ok(s) = input.try_parse(parse_background_image) {
                source = Some(s);
                progressed = true;
                continue;
            }
        }
        if slice.is_none() {
            if let Ok((s, w)) = input.try_parse(parse_border_image_slice_group) {
                slice = Some(s);
                if w.is_some() {
                    width = w;
                }
                progressed = true;
                continue;
            }
        }
        if !saw_repeat && input.try_parse(parse_border_image_repeat).is_ok() {
            saw_repeat = true;
            progressed = true;
        }
    }

    if source.is_none() && slice.is_none() && width.is_none() && !saw_repeat {
        return Err(());
    }

    let mut bi = BorderImage::default();
    if let Some(s) = source {
        bi.source = s;
    }
    if let Some((sl, fill)) = slice {
        bi.slice = sl;
        bi.fill = fill;
    }
    if let Some(w) = width {
        bi.width = w;
    }
    Ok(bi)
}

/// Expand 1-4 values to (top, right, bottom, left) per CSS shorthand rules.
fn expand_four<T: Copy>(values: Vec<T>) -> Result<(T, T, T, T), ()> {
    match values.len() {
        1 => Ok((values[0], values[0], values[0], values[0])),
        2 => Ok((values[0], values[1], values[0], values[1])),
        3 => Ok((values[0], values[1], values[2], values[1])),
        4 => Ok((values[0], values[1], values[2], values[3])),
        _ => Err(()),
    }
}

fn parse_shorthand_lpa<'i, 't>(
    input: &mut Parser<'i, 't>,
) -> Result<Vec<LengthPercentageAuto>, ()> {
    let mut values = Vec::with_capacity(4);
    for _ in 0..4 {
        match input.try_parse(parse_length_percentage_auto) {
            Ok(v) => values.push(v),
            Err(()) => break,
        }
    }
    if values.is_empty() {
        Err(())
    } else {
        Ok(values)
    }
}

fn parse_shorthand_lp<'i, 't>(input: &mut Parser<'i, 't>) -> Result<Vec<LengthPercentage>, ()> {
    let mut values = Vec::with_capacity(4);
    for _ in 0..4 {
        match input.try_parse(parse_length_percentage) {
            Ok(v) => values.push(v),
            Err(()) => break,
        }
    }
    if values.is_empty() {
        Err(())
    } else {
        Ok(values)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_basic_stylesheet() {
        let css = r#"
            .container {
                display: flex;
                flex-direction: column;
                width: 100px;
                height: 50%;
                color: #ff0000;
            }
        "#;
        let sheet = parse_stylesheet(css).unwrap();
        assert_eq!(sheet.rules.len(), 1);
        assert_eq!(sheet.rules[0].declarations.len(), 5);
    }

    #[test]
    fn parse_multiple_rules() {
        let css = r#"
            .a { display: flex; }
            .b { display: grid; }
        "#;
        let sheet = parse_stylesheet(css).unwrap();
        assert_eq!(sheet.rules.len(), 2);
    }

    #[test]
    fn parse_named_color() {
        let css = ".x { color: red; }";
        let sheet = parse_stylesheet(css).unwrap();
        let decl = &sheet.rules[0].declarations[0];
        match &decl.property {
            CssProperty::Color(c) => {
                assert!((c.r - 1.0).abs() < 0.01);
                assert!(c.g.abs() < 0.01);
                assert!(c.b.abs() < 0.01);
            }
            other => panic!("expected Color, got {:?}", other),
        }
    }

    #[test]
    fn parse_hex_color_variants() {
        let css = ".x { color: #00ff00; background-color: #0000ff80; }";
        let sheet = parse_stylesheet(css).unwrap();
        match &sheet.rules[0].declarations[0].property {
            CssProperty::Color(c) => {
                assert!(c.r.abs() < 0.01);
                assert!((c.g - 1.0).abs() < 0.01);
                assert!(c.b.abs() < 0.01);
            }
            other => panic!("expected Color, got {:?}", other),
        }
        match &sheet.rules[0].declarations[1].property {
            CssProperty::BackgroundColor(c) => {
                assert!(c.r.abs() < 0.01);
                assert!(c.g.abs() < 0.01);
                assert!((c.b - 1.0).abs() < 0.01);
                assert!((c.a - 0.502).abs() < 0.01);
            }
            other => panic!("expected BackgroundColor, got {:?}", other),
        }
    }

    #[test]
    fn parse_important() {
        let css = ".x { color: red !important; }";
        let sheet = parse_stylesheet(css).unwrap();
        assert!(sheet.rules[0].declarations[0].important);
    }

    #[test]
    fn invalid_value_skipped() {
        let css = ".x { width: banana; color: red; }";
        let sheet = parse_stylesheet(css).unwrap();
        assert_eq!(sheet.rules[0].declarations.len(), 1);
        match &sheet.rules[0].declarations[0].property {
            CssProperty::Color(_) => {}
            other => panic!("expected Color, got {:?}", other),
        }
    }

    #[test]
    fn parse_zero_without_unit() {
        let css = ".x { padding-top: 0; }";
        let sheet = parse_stylesheet(css).unwrap();
        match &sheet.rules[0].declarations[0].property {
            CssProperty::PaddingTop(LengthPercentage::Px(v)) => {
                assert!((v - 0.0).abs() < f32::EPSILON);
            }
            other => panic!("expected PaddingTop(Px(0)), got {:?}", other),
        }
    }

    #[test]
    fn parse_font_weight_keywords() {
        let css = ".x { font-weight: bold; }";
        let sheet = parse_stylesheet(css).unwrap();
        match &sheet.rules[0].declarations[0].property {
            CssProperty::FontWeight(700) => {}
            other => panic!("expected FontWeight(700), got {:?}", other),
        }
    }

    #[test]
    fn parse_hsl_red() {
        let css = ".x { color: hsl(0, 100%, 50%); }";
        let sheet = parse_stylesheet(css).unwrap();
        match &sheet.rules[0].declarations[0].property {
            CssProperty::Color(c) => {
                assert!((c.r - 1.0).abs() < 0.01, "r={}", c.r);
                assert!(c.g.abs() < 0.01, "g={}", c.g);
                assert!(c.b.abs() < 0.01, "b={}", c.b);
                assert!((c.a - 1.0).abs() < 0.01, "a={}", c.a);
            }
            other => panic!("expected Color, got {:?}", other),
        }
    }

    #[test]
    fn parse_hsl_green() {
        let css = ".x { color: hsl(120, 100%, 50%); }";
        let sheet = parse_stylesheet(css).unwrap();
        match &sheet.rules[0].declarations[0].property {
            CssProperty::Color(c) => {
                assert!(c.r.abs() < 0.01, "r={}", c.r);
                assert!((c.g - 1.0).abs() < 0.01, "g={}", c.g);
                assert!(c.b.abs() < 0.01, "b={}", c.b);
            }
            other => panic!("expected Color, got {:?}", other),
        }
    }

    #[test]
    fn parse_hsl_blue() {
        let css = ".x { color: hsl(240, 100%, 50%); }";
        let sheet = parse_stylesheet(css).unwrap();
        match &sheet.rules[0].declarations[0].property {
            CssProperty::Color(c) => {
                assert!(c.r.abs() < 0.01, "r={}", c.r);
                assert!(c.g.abs() < 0.01, "g={}", c.g);
                assert!((c.b - 1.0).abs() < 0.01, "b={}", c.b);
            }
            other => panic!("expected Color, got {:?}", other),
        }
    }

    #[test]
    fn parse_hsl_black() {
        let css = ".x { color: hsl(0, 0%, 0%); }";
        let sheet = parse_stylesheet(css).unwrap();
        match &sheet.rules[0].declarations[0].property {
            CssProperty::Color(c) => {
                assert!(c.r.abs() < 0.01);
                assert!(c.g.abs() < 0.01);
                assert!(c.b.abs() < 0.01);
            }
            other => panic!("expected Color, got {:?}", other),
        }
    }

    #[test]
    fn parse_hsl_white() {
        let css = ".x { color: hsl(0, 0%, 100%); }";
        let sheet = parse_stylesheet(css).unwrap();
        match &sheet.rules[0].declarations[0].property {
            CssProperty::Color(c) => {
                assert!((c.r - 1.0).abs() < 0.01);
                assert!((c.g - 1.0).abs() < 0.01);
                assert!((c.b - 1.0).abs() < 0.01);
            }
            other => panic!("expected Color, got {:?}", other),
        }
    }

    #[test]
    fn parse_hsla_with_alpha() {
        let css = ".x { color: hsla(0, 100%, 50%, 0.5); }";
        let sheet = parse_stylesheet(css).unwrap();
        match &sheet.rules[0].declarations[0].property {
            CssProperty::Color(c) => {
                assert!((c.r - 1.0).abs() < 0.01, "r={}", c.r);
                assert!(c.g.abs() < 0.01, "g={}", c.g);
                assert!(c.b.abs() < 0.01, "b={}", c.b);
                assert!((c.a - 0.5).abs() < 0.01, "a={}", c.a);
            }
            other => panic!("expected Color, got {:?}", other),
        }
    }

    #[test]
    fn parse_grid_template() {
        let css = ".x { grid-template-columns: 100px 1fr auto; }";
        let sheet = parse_stylesheet(css).unwrap();
        match &sheet.rules[0].declarations[0].property {
            CssProperty::GridTemplateColumns(tracks) => {
                assert_eq!(tracks.len(), 3);
                assert_eq!(tracks[0], TrackSize::Px(100.0));
                assert_eq!(tracks[1], TrackSize::Fr(1.0));
                assert_eq!(tracks[2], TrackSize::Auto);
            }
            other => panic!("expected GridTemplateColumns, got {:?}", other),
        }
    }

    #[test]
    fn parses_visibility_keyword() {
        for (css, expected) in [
            (".x { visibility: hidden; }", Visibility::Hidden),
            (".x { visibility: visible; }", Visibility::Visible),
        ] {
            let sheet = parse_stylesheet(css).unwrap();
            match &sheet.rules[0].declarations[0].property {
                CssProperty::Visibility(v) => assert_eq!(*v, expected),
                other => panic!("expected Visibility, got {other:?}"),
            }
        }
    }

    #[test]
    fn invalid_visibility_value_reported() {
        let (sheet, diags) = parse_stylesheet_with_diagnostics(".x { visibility: banana; }");
        assert!(sheet.rules[0].declarations.is_empty());
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].reason, CssDropReason::UnsupportedValue);
        assert_eq!(diags[0].property.as_deref(), Some("visibility"));
    }

    #[test]
    fn checked_and_disabled_pseudo_classes_are_supported_selectors() {
        // As of W16 these parse cleanly and produce a rule with no diagnostics
        // (they were `UnsupportedSelector` drops before this wave).
        for css in [
            ".toggle:checked { background-color: red; }",
            "input:disabled { opacity: 0.5; }",
        ] {
            let (sheet, diags) = parse_stylesheet_with_diagnostics(css);
            assert_eq!(sheet.rules.len(), 1, "rule should survive for {css:?}");
            assert!(
                diags.is_empty(),
                "no diagnostics for {css:?}, got {diags:?}"
            );
        }
    }

    // -----------------------------------------------------------------------
    // Drop diagnostics (Wave 13): the runtime now reports what it silently
    // dropped before. These assert classification + location, and that valid
    // CSS still applies exactly as before (diagnostics are additive only).
    // -----------------------------------------------------------------------

    #[test]
    fn valid_css_yields_no_diagnostics() {
        let css = r#"
            .container {
                display: flex;
                flex-direction: column;
                width: 100px;
                height: 50%;
                color: #ff0000;
                margin: 8px 16px;
            }
            #main:hover { background-color: blue; }
            div > span { opacity: 0.5; }
        "#;
        let (sheet, diags) = parse_stylesheet_with_diagnostics(css);
        assert!(
            diags.is_empty(),
            "valid CSS must not produce diagnostics, got {diags:?}"
        );
        assert_eq!(sheet.rules.len(), 3);
    }

    #[test]
    fn unknown_property_reported_and_valid_decls_survive() {
        let css = ".x { wiggle: 3px; color: red; }";
        let (sheet, diags) = parse_stylesheet_with_diagnostics(css);
        // The valid declaration still applies — zero behavior change.
        assert_eq!(sheet.rules[0].declarations.len(), 1);
        assert!(matches!(
            sheet.rules[0].declarations[0].property,
            CssProperty::Color(_)
        ));
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].reason, CssDropReason::UnknownProperty);
        assert_eq!(diags[0].property.as_deref(), Some("wiggle"));
        assert_eq!(diags[0].location.line, 1);
        assert!(diags[0].snippet.contains("wiggle"));
    }

    #[test]
    fn unsupported_value_reported() {
        let css = ".x { width: banana; }";
        let (sheet, diags) = parse_stylesheet_with_diagnostics(css);
        assert!(sheet.rules[0].declarations.is_empty());
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].reason, CssDropReason::UnsupportedValue);
        assert_eq!(diags[0].property.as_deref(), Some("width"));
        assert_eq!(diags[0].location.line, 1);
    }

    #[test]
    fn unsupported_selector_reported() {
        // `:enabled` is not in the runtime's supported pseudo-class set, and a
        // pseudo-element is never supported. Both drop the whole rule.
        // (`:checked`/`:disabled` are supported as of W16, so they no longer
        // qualify as unsupported-selector fixtures.)
        for css in [".x:enabled { color: red; }", ".x::before { color: red; }"] {
            let (sheet, diags) = parse_stylesheet_with_diagnostics(css);
            assert!(sheet.rules.is_empty(), "rule should be dropped for {css:?}");
            assert_eq!(diags.len(), 1, "one diagnostic for {css:?}");
            assert_eq!(diags[0].reason, CssDropReason::UnsupportedSelector);
            assert!(diags[0].property.is_none());
        }
    }

    #[test]
    fn unsupported_at_rule_reported_without_leaking_inner_rules() {
        for css in [
            "@media screen { .x { color: red; } }",
            "@font-face { font-family: x; }",
            "@keyframes spin { from { opacity: 0; } }",
        ] {
            let (sheet, diags) = parse_stylesheet_with_diagnostics(css);
            assert!(
                sheet.rules.is_empty(),
                "at-rule and its body should be dropped for {css:?}"
            );
            assert_eq!(diags.len(), 1, "one diagnostic for {css:?}");
            assert_eq!(diags[0].reason, CssDropReason::UnsupportedAtRule);
        }
    }

    #[test]
    fn malformed_rule_reported() {
        // A selector with no declaration block.
        let (sheet, diags) = parse_stylesheet_with_diagnostics(".x");
        assert!(sheet.rules.is_empty());
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].reason, CssDropReason::MalformedSyntax);
    }

    #[test]
    fn stray_token_after_valid_rule_reported() {
        // The valid rule still applies; the trailing stray brace is reported.
        let (sheet, diags) = parse_stylesheet_with_diagnostics(".x { color: red; } }");
        assert_eq!(sheet.rules.len(), 1);
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].reason, CssDropReason::MalformedSyntax);
    }

    #[test]
    fn diagnostics_are_sorted_by_source_position() {
        let css = ".a { wiggle: 1px; }\n.b:enabled { color: red; }\n.c { height: banana; }";
        let (_sheet, diags) = parse_stylesheet_with_diagnostics(css);
        assert_eq!(diags.len(), 3);
        // Emitted in source order across lines 1, 2, 3.
        assert_eq!(diags[0].reason, CssDropReason::UnknownProperty);
        assert_eq!(diags[0].location.line, 1);
        assert_eq!(diags[1].reason, CssDropReason::UnsupportedSelector);
        assert_eq!(diags[1].location.line, 2);
        assert_eq!(diags[2].reason, CssDropReason::UnsupportedValue);
        assert_eq!(diags[2].location.line, 3);
    }

    #[test]
    fn multiple_declaration_drops_in_one_rule() {
        let css = ".x { wiggle: 1px; width: banana; color: red; }";
        let (sheet, diags) = parse_stylesheet_with_diagnostics(css);
        assert_eq!(sheet.rules[0].declarations.len(), 1, "only color survives");
        assert_eq!(diags.len(), 2);
        assert_eq!(diags[0].reason, CssDropReason::UnknownProperty);
        assert_eq!(diags[1].reason, CssDropReason::UnsupportedValue);
    }

    #[test]
    fn inline_style_diagnostics() {
        let (decls, diags) = parse_inline_style_with_diagnostics("width: banana; color: red");
        assert_eq!(decls.len(), 1, "valid color declaration survives");
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].reason, CssDropReason::UnsupportedValue);
        assert_eq!(diags[0].property.as_deref(), Some("width"));
    }

    #[test]
    fn diagnostic_display_is_actionable() {
        let css = ".x { wiggle: 3px; }";
        let (_sheet, diags) = parse_stylesheet_with_diagnostics(css);
        let rendered = diags[0].to_string();
        assert!(rendered.contains("unknown property"), "{rendered}");
        assert!(rendered.contains("wiggle"), "{rendered}");
        assert!(rendered.contains("line 1"), "{rendered}");
        assert_eq!(diags[0].reason.slug(), "unknown-property");
    }

    #[test]
    fn parse_stylesheet_wrapper_matches_diagnostic_variant() {
        // The thin `parse_stylesheet` wrapper produces the exact same rules the
        // diagnostic-collecting variant does.
        let css = ".x { wiggle: 3px; color: red; } .y:checked { color: blue; }";
        let sheet = parse_stylesheet(css).unwrap();
        let (sheet2, _diags) = parse_stylesheet_with_diagnostics(css);
        assert_eq!(sheet, sheet2);
    }

    #[test]
    fn parse_per_side_border_colors() {
        let css = ".x { border-top-color: #ff0000; border-right-color: #00ff00; \
                   border-bottom-color: #0000ff; border-left-color: #ffffff; }";
        let sheet = parse_stylesheet(css).unwrap();
        let props: Vec<_> = sheet.rules[0]
            .declarations
            .iter()
            .map(|d| d.property.clone())
            .collect();
        assert!(matches!(props[0], CssProperty::BorderTopColor(c) if (c.r - 1.0).abs() < 0.01));
        assert!(matches!(props[1], CssProperty::BorderRightColor(c) if (c.g - 1.0).abs() < 0.01));
        assert!(matches!(props[2], CssProperty::BorderBottomColor(c) if (c.b - 1.0).abs() < 0.01));
        assert!(matches!(props[3], CssProperty::BorderLeftColor(c) if (c.r - 1.0).abs() < 0.01));
    }

    #[test]
    fn parse_border_color_shorthand_one_value_fills_all_sides() {
        let css = ".x { border-color: red; }";
        let sheet = parse_stylesheet(css).unwrap();
        match &sheet.rules[0].declarations[0].property {
            CssProperty::BorderColor(t, r, b, l) => {
                for c in [t, r, b, l] {
                    assert!((c.r - 1.0).abs() < 0.01 && c.g.abs() < 0.01 && c.b.abs() < 0.01);
                }
            }
            other => panic!("expected BorderColor, got {other:?}"),
        }
    }

    fn single_property(css: &str) -> CssProperty {
        let sheet = parse_stylesheet(css).unwrap();
        sheet.rules[0].declarations[0].property.clone()
    }

    #[test]
    fn parse_border_image_slice_single_number_fills_all_sides() {
        match single_property(".x { border-image-slice: 30; }") {
            CssProperty::BorderImageSlice(sides, fill) => {
                assert!(!fill);
                for v in [sides.top, sides.right, sides.bottom, sides.left] {
                    assert_eq!(v, BorderImageSliceValue::Number(30.0));
                }
            }
            other => panic!("expected BorderImageSlice, got {other:?}"),
        }
    }

    #[test]
    fn parse_border_image_slice_percent_and_fill() {
        match single_property(".x { border-image-slice: 25% fill; }") {
            CssProperty::BorderImageSlice(sides, fill) => {
                assert!(fill);
                assert_eq!(sides.top, BorderImageSliceValue::Percent(25.0));
            }
            other => panic!("expected BorderImageSlice, got {other:?}"),
        }
    }

    #[test]
    fn parse_border_image_slice_fill_before_values() {
        match single_property(".x { border-image-slice: fill 10 20; }") {
            CssProperty::BorderImageSlice(sides, fill) => {
                assert!(fill);
                assert_eq!(sides.top, BorderImageSliceValue::Number(10.0));
                assert_eq!(sides.right, BorderImageSliceValue::Number(20.0));
                assert_eq!(sides.bottom, BorderImageSliceValue::Number(10.0));
                assert_eq!(sides.left, BorderImageSliceValue::Number(20.0));
            }
            other => panic!("expected BorderImageSlice, got {other:?}"),
        }
    }

    #[test]
    fn parse_border_image_slice_four_values() {
        match single_property(".x { border-image-slice: 1 2 3 4; }") {
            CssProperty::BorderImageSlice(sides, _) => {
                assert_eq!(sides.top, BorderImageSliceValue::Number(1.0));
                assert_eq!(sides.right, BorderImageSliceValue::Number(2.0));
                assert_eq!(sides.bottom, BorderImageSliceValue::Number(3.0));
                assert_eq!(sides.left, BorderImageSliceValue::Number(4.0));
            }
            other => panic!("expected BorderImageSlice, got {other:?}"),
        }
    }

    #[test]
    fn parse_border_image_width_px_number_auto() {
        match single_property(".x { border-image-width: 8px 2 auto 4px; }") {
            CssProperty::BorderImageWidth(sides) => {
                assert_eq!(sides.top, BorderImageWidthValue::Px(8.0));
                assert_eq!(sides.right, BorderImageWidthValue::Number(2.0));
                assert_eq!(sides.bottom, BorderImageWidthValue::Auto);
                assert_eq!(sides.left, BorderImageWidthValue::Px(4.0));
            }
            other => panic!("expected BorderImageWidth, got {other:?}"),
        }
    }

    #[test]
    fn parse_border_image_source_url_and_none() {
        match single_property(".x { border-image-source: url(\"ui/panel.png\"); }") {
            CssProperty::BorderImageSource(s) => assert_eq!(s, "ui/panel.png"),
            other => panic!("expected BorderImageSource, got {other:?}"),
        }
        match single_property(".x { border-image-source: none; }") {
            CssProperty::BorderImageSource(s) => assert!(s.is_empty()),
            other => panic!("expected BorderImageSource, got {other:?}"),
        }
    }

    #[test]
    fn parse_border_image_repeat_accepted_not_dropped() {
        // `border-image-repeat` must parse (not surface as a diagnostic) even
        // though only stretch is honored.
        let (sheet, diags) =
            parse_stylesheet_with_diagnostics(".x { border-image-repeat: round space; }");
        assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
        assert!(matches!(
            sheet.rules[0].declarations[0].property,
            CssProperty::BorderImageRepeat
        ));
    }

    #[test]
    fn parse_border_image_shorthand_source_slice_fill() {
        match single_property(".x { border-image: url(\"ui/frame.png\") 30 fill; }") {
            CssProperty::BorderImage(bi) => {
                assert_eq!(bi.source, "ui/frame.png");
                assert!(bi.fill);
                assert_eq!(bi.slice.top, BorderImageSliceValue::Number(30.0));
                // width unspecified -> initial `auto`.
                assert_eq!(bi.width.top, BorderImageWidthValue::Auto);
            }
            other => panic!("expected BorderImage, got {other:?}"),
        }
    }

    #[test]
    fn parse_border_image_shorthand_slice_slash_width() {
        match single_property(".x { border-image: url(\"f.png\") 12 24 / 6px 8px; }") {
            CssProperty::BorderImage(bi) => {
                assert_eq!(bi.slice.top, BorderImageSliceValue::Number(12.0));
                assert_eq!(bi.slice.right, BorderImageSliceValue::Number(24.0));
                assert_eq!(bi.width.top, BorderImageWidthValue::Px(6.0));
                assert_eq!(bi.width.right, BorderImageWidthValue::Px(8.0));
            }
            other => panic!("expected BorderImage, got {other:?}"),
        }
    }

    #[test]
    fn parse_border_image_shorthand_with_outset_and_repeat_ignored() {
        // outset (`/ 4`) and repeat (`round`) parse but do not error.
        match single_property(".x { border-image: url(\"f.png\") 30 fill / 30px / 4 round; }") {
            CssProperty::BorderImage(bi) => {
                assert!(bi.fill);
                assert_eq!(bi.width.top, BorderImageWidthValue::Px(30.0));
            }
            other => panic!("expected BorderImage, got {other:?}"),
        }
    }

    #[test]
    fn border_image_is_not_reported_as_unknown_property() {
        // W13 regression guard: border-image longhands/shorthand now parse and
        // must not surface as unknown-property diagnostics.
        for css in [
            ".x { border-image-source: url(\"a.png\"); }",
            ".x { border-image-slice: 10 fill; }",
            ".x { border-image-width: 4px; }",
            ".x { border-image: url(\"a.png\") 10 fill; }",
        ] {
            let (_sheet, diags) = parse_stylesheet_with_diagnostics(css);
            assert!(
                diags.is_empty(),
                "unexpected diagnostics for {css:?}: {diags:?}"
            );
        }
    }

    #[test]
    fn parse_border_color_shorthand_two_values_vertical_horizontal() {
        // Two values -> top/bottom = first, right/left = second (CSS box rule).
        let css = ".x { border-color: #ff0000 #00ff00; }";
        let sheet = parse_stylesheet(css).unwrap();
        match &sheet.rules[0].declarations[0].property {
            CssProperty::BorderColor(t, r, b, l) => {
                assert!((t.r - 1.0).abs() < 0.01, "top red");
                assert!((b.r - 1.0).abs() < 0.01, "bottom red");
                assert!((r.g - 1.0).abs() < 0.01, "right green");
                assert!((l.g - 1.0).abs() < 0.01, "left green");
            }
            other => panic!("expected BorderColor, got {other:?}"),
        }
    }
}

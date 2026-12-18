//! Units whose length is decided by the element a declaration wins on.
//!
//! A length written in `px` says the same thing wherever it is written. `em`
//! and `rem` do not: they are multiples of the element's own computed font
//! size and of the document root's, so a value that uses one has no reading
//! until the cascade knows which element took it. Nor do `ch` and `ex`, which
//! are measured in the element's first available font, `lh` and `rlh`, which
//! are the element's and the root's computed line heights, or `vw`, `vh`,
//! `vmin` and `vmax`, which are hundredths of the box the document is laid
//! out in.
//!
//! They are resolved on the token stream, before any grammar reads it: the
//! unit becomes the pixel length it stands for on that element. Every place a
//! length may be written takes these units without knowing they exist,
//! `calc()` included, because by the time the grammar runs there is nothing
//! left but pixels.

use std::borrow::Cow;
use std::ops::Range;

use cssparser::{ParseError, Parser, Token};

/// The font size an element has before any declaration sets one.
pub const INITIAL_FONT_SIZE: f32 = 16.0;

/// The line height in pixels an element has before any declaration sets its
/// font size or line height: `normal` at the initial font size.
pub(crate) fn initial_line_height() -> f32 {
    crate::property::LineHeight::Normal.resolve(INITIAL_FONT_SIZE, FontUnitMetrics::default())
}

/// The box `vw`, `vh`, `vmin` and `vmax` are hundredths of: what the document
/// is laid out in, which is also what a percentage on the root element covers.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Viewport {
    /// Its width in pixels.
    pub width: f32,
    /// Its height in pixels.
    pub height: f32,
}

impl Viewport {
    /// The viewport of a document that is laid out in nothing: a canvas with
    /// no window covers no pixels, and a `vw` on it is worth none.
    pub const ZERO: Self = Self {
        width: 0.0,
        height: 0.0,
    };

    /// The shorter of its axes, which `vmin` is a hundredth of.
    fn shorter(self) -> f32 {
        self.width.min(self.height)
    }

    /// The longer of its axes, which `vmax` is a hundredth of.
    fn longer(self) -> f32 {
        self.width.max(self.height)
    }
}

/// How far in from each edge of the surface the document is free to be read.
///
/// A notch, a rounded corner or a system bar covers part of the box a document
/// is laid out in without taking it away, so the box keeps its size and the
/// covered strips are reported separately. `env(safe-area-inset-top)` and its
/// three siblings are those strips, in layout pixels; a surface that covers
/// nothing reports zero on all four sides, which is what every desktop window
/// does.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SafeArea {
    /// The strip along the top edge.
    pub top: f32,
    /// The strip along the right edge.
    pub right: f32,
    /// The strip along the bottom edge.
    pub bottom: f32,
    /// The strip along the left edge.
    pub left: f32,
}

impl SafeArea {
    /// The insets of a surface that covers nothing.
    pub const ZERO: Self = Self {
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
        left: 0.0,
    };

    /// The strip along `side`.
    pub fn inset(self, side: Side) -> f32 {
        match side {
            Side::Top => self.top,
            Side::Right => self.right,
            Side::Bottom => self.bottom,
            Side::Left => self.left,
        }
    }
}

/// One edge of the surface, which one safe-area inset is measured in from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

impl Side {
    /// The word this side is written as.
    pub fn keyword(self) -> &'static str {
        match self {
            Side::Top => "top",
            Side::Right => "right",
            Side::Bottom => "bottom",
            Side::Left => "left",
        }
    }

    /// The side `name` asks about when it names a safe-area inset, in the one
    /// spelling both an `env()` and a media feature use.
    pub fn inset_named(name: &str) -> Option<Self> {
        match name.strip_prefix("safe-area-inset-")? {
            "top" => Some(Side::Top),
            "right" => Some(Side::Right),
            "bottom" => Some(Side::Bottom),
            "left" => Some(Side::Left),
            _ => None,
        }
    }
}

/// What `ch` and `ex` measure in one font, and the vertical metrics its
/// inline boxes are laid out with, each as a fraction of its em.
///
/// A font that does not state one leaves it `None`: `ch` and `ex` are then
/// the half em CSS Values 4 § 6.1.1 assumes when the font cannot say, and
/// layout falls back for the others.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FontUnitMetrics {
    /// The advance of the `0` (U+0030) glyph, which one `ch` is.
    pub zero_advance: Option<f32>,
    /// The x-height, which one `ex` is.
    pub x_height: Option<f32>,
    /// How far the font rises above the baseline: the top of an inline
    /// box's content area (CSS 2.1 §10.6.1).
    pub ascent: Option<f32>,
    /// How far the font drops below the baseline, as a positive distance:
    /// the bottom of an inline box's content area.
    pub descent: Option<f32>,
    /// The gap the font asks for between lines.
    pub line_gap: Option<f32>,
}

/// The fraction of an em `ch` and `ex` stand for when the font gives none.
const FONT_UNIT_FALLBACK: f32 = 0.5;

/// The line height in ems `normal` stands for when the font states no
/// vertical metrics.
const NORMAL_LINE_HEIGHT_FALLBACK: f32 = 1.2;

impl FontUnitMetrics {
    /// One `ch`, in ems.
    fn ch(self) -> f32 {
        self.zero_advance.unwrap_or(FONT_UNIT_FALLBACK)
    }

    /// One `ex`, in ems.
    fn ex(self) -> f32 {
        self.x_height.unwrap_or(FONT_UNIT_FALLBACK)
    }

    /// What `line-height: normal` is worth, in ems: the font's ascent, descent
    /// and line gap, or 1.2 when it states no ascent and descent.
    pub(crate) fn normal_line_height(self) -> f32 {
        match (self.ascent, self.descent) {
            (Some(ascent), Some(descent)) => ascent + descent + self.line_gap.unwrap_or(0.0),
            _ => NORMAL_LINE_HEIGHT_FALLBACK,
        }
    }
}

/// Where the cascade finds the `ch` and `ex` of an element's first available
/// font.
///
/// The style engine knows an element's `font-family`, `font-weight` and
/// `font-style` but holds no fonts; whoever does answers through this. `()`
/// knows no font, so it answers every query with the fallback.
pub trait FontMetrics {
    /// The metrics of the first available font of `family` at `weight` and
    /// `style`.
    fn unit_metrics(&self, family: &str, weight: u16, style: crate::property::FontStyle) -> FontUnitMetrics;
}

impl FontMetrics for () {
    fn unit_metrics(&self, _family: &str, _weight: u16, _style: crate::property::FontStyle) -> FontUnitMetrics {
        FontUnitMetrics::default()
    }
}

/// What the element-dependent units are worth on one element.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Context {
    /// The element's own computed font size, which `em`, `ch` and `ex` are
    /// multiples of.
    pub font_size: f32,
    /// The document root's computed font size, which `rem` derives from.
    pub root_font_size: f32,
    /// The element's own computed line height in pixels, which `lh` is.
    pub line_height: f32,
    /// The document root's computed line height in pixels, which `rlh` is.
    pub root_line_height: f32,
    /// The element's first available font, which `ch` and `ex` measure in.
    pub font_metrics: FontUnitMetrics,
    /// The box the document is laid out in, which the viewport units are
    /// hundredths of.
    pub viewport: Viewport,
    /// Nearest query container box enclosing the element, for container query units (`cqw`, etc.).
    pub container: Option<crate::media::container::ContainerBox>,
    /// The strips of that box the surface covers, which the safe-area
    /// environment values are worth.
    pub safe_area: SafeArea,
    /// Bottom height occupied by the on-screen keyboard, which `env(keyboard-inset-bottom)` reads.
    pub keyboard_inset_bottom: f32,
}

impl Default for Context {
    /// The context of an element whose font size, and the root's, are still
    /// the initial one.
    fn default() -> Self {
        Self {
            font_size: INITIAL_FONT_SIZE,
            root_font_size: INITIAL_FONT_SIZE,
            line_height: initial_line_height(),
            root_line_height: initial_line_height(),
            font_metrics: FontUnitMetrics::default(),
            viewport: Viewport::ZERO,
            container: None,
            safe_area: SafeArea::ZERO,
            keyboard_inset_bottom: 0.0,
        }
    }
}

impl Context {
    fn container_width(&self) -> f32 {
        match self.container {
            Some(c)
                if matches!(
                    c.kind,
                    crate::property::ContainerType::InlineSize | crate::property::ContainerType::Size
                ) =>
            {
                c.width
            }
            _ => self.viewport.width,
        }
    }

    fn container_height(&self) -> f32 {
        match self.container {
            Some(c) if c.kind == crate::property::ContainerType::Size => c.height,
            _ => self.viewport.height,
        }
    }
}

/// The element-dependent units a token stream uses.
///
/// A computed value records what it was resolved against, so a change to that
/// restyles the elements whose values used it and leaves the rest alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UnitDependencies {
    font: bool,
    font_metrics: bool,
    root_font: bool,
    viewport_width: bool,
    viewport_height: bool,
    container: bool,
    safe_area: bool,
    keyboard_inset: bool,
}

impl UnitDependencies {
    /// Whether the value depends on anything outside itself at all.
    pub fn any(self) -> bool {
        self.font
            || self.font_metrics
            || self.root_font
            || self.viewport_width
            || self.viewport_height
            || self.container
            || self.safe_area
            || self.keyboard_inset
    }

    /// Whether it used a unit relative to the element's own font size or line
    /// height (`em`, `ch`, `ex`, `lh`).
    pub fn font(self) -> bool {
        self.font
    }

    /// Whether it measured in the element's first available font (`ch`,
    /// `ex`, and `lh` when the line height is `normal`), whose metrics change when the fonts that can be used do.
    pub fn font_metrics(self) -> bool {
        self.font_metrics
    }

    /// Whether it used a unit relative to the root element's font size or
    /// line height (`rem`, `rlh`).
    pub fn root_font(self) -> bool {
        self.root_font
    }

    /// Whether it used a unit the viewport's width decides.
    pub fn viewport_width(self) -> bool {
        self.viewport_width
    }

    /// Whether it used a unit the viewport's height decides.
    pub fn viewport_height(self) -> bool {
        self.viewport_height
    }

    /// Whether it used a container query length unit (`cqw`, `cqh`, etc.).
    pub fn container(self) -> bool {
        self.container
    }

    /// Whether it read a safe-area inset, which the surface decides.
    pub fn safe_area(self) -> bool {
        self.safe_area
    }

    /// These dependencies, with the safe area added when `read` says one of
    /// its insets was read.
    /// Whether it read an on-screen keyboard inset (`env(keyboard-inset-bottom)`).
    pub fn keyboard_inset(self) -> bool {
        self.keyboard_inset
    }

    pub(crate) fn with_safe_area(self, read: bool) -> Self {
        Self {
            safe_area: self.safe_area || read,
            ..self
        }
    }

    pub(crate) fn with_keyboard_inset(self, read: bool) -> Self {
        Self {
            keyboard_inset: self.keyboard_inset || read,
            ..self
        }
    }

    /// Everything either side depends on.
    pub fn union(self, other: Self) -> Self {
        Self {
            font: self.font || other.font,
            font_metrics: self.font_metrics || other.font_metrics,
            root_font: self.root_font || other.root_font,
            viewport_width: self.viewport_width || other.viewport_width,
            viewport_height: self.viewport_height || other.viewport_height,
            container: self.container || other.container,
            safe_area: self.safe_area || other.safe_area,
            keyboard_inset: self.keyboard_inset || other.keyboard_inset,
        }
    }

    fn with(self, unit: Unit) -> Self {
        match unit {
            Unit::Em => Self { font: true, ..self },
            Unit::Ch | Unit::Ex | Unit::Lh => Self {
                font: true,
                font_metrics: true,
                ..self
            },
            Unit::Rem | Unit::Rlh => Self {
                root_font: true,
                ..self
            },
            Unit::ViewportWidth => Self {
                viewport_width: true,
                ..self
            },
            Unit::ViewportHeight => Self {
                viewport_height: true,
                ..self
            },
            Unit::ViewportShorter | Unit::ViewportLonger => Self {
                viewport_width: true,
                viewport_height: true,
                ..self
            },
            Unit::ContainerWidth => Self {
                container: true,
                viewport_width: true,
                ..self
            },
            Unit::ContainerHeight => Self {
                container: true,
                viewport_height: true,
                ..self
            },
            Unit::ContainerMin | Unit::ContainerMax => Self {
                container: true,
                viewport_width: true,
                viewport_height: true,
                ..self
            },
        }
    }
}

/// A unit the element decides the length of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unit {
    /// The element's own computed font size (`em`).
    Em,
    /// The advance of `0` in the element's first available font (`ch`).
    Ch,
    /// The x-height of the element's first available font (`ex`).
    Ex,
    /// The element's own computed line height (`lh`).
    Lh,
    /// The root element's computed font size (`rem`).
    Rem,
    /// The root element's computed line height (`rlh`).
    Rlh,
    /// A hundredth of the viewport's width (`vw`, `dvw`, `svw`, `lvw`, `dvi`).
    ViewportWidth,
    /// A hundredth of the viewport's height (`vh`, `dvh`, `svh`, `lvh`, `dvb`).
    ViewportHeight,
    /// A hundredth of the viewport's shorter axis.
    ViewportShorter,
    /// A hundredth of the viewport's longer axis.
    ViewportLonger,
    /// A hundredth of the enclosing query container's width (`cqw`, `cqi`).
    ContainerWidth,
    /// A hundredth of the enclosing query container's height (`cqh`, `cqb`).
    ContainerHeight,
    /// Smaller container axis (`cqmin`).
    ContainerMin,
    /// Larger container axis (`cqmax`).
    ContainerMax,
}

impl Unit {
    /// The unit `written` names, when it is one of these. Unit identifiers are
    /// ASCII case-insensitive.
    fn named(written: &str) -> Option<Self> {
        if written.eq_ignore_ascii_case("em") {
            Some(Self::Em)
        } else if written.eq_ignore_ascii_case("ch") {
            Some(Self::Ch)
        } else if written.eq_ignore_ascii_case("ex") {
            Some(Self::Ex)
        } else if written.eq_ignore_ascii_case("lh") {
            Some(Self::Lh)
        } else if written.eq_ignore_ascii_case("rem") {
            Some(Self::Rem)
        } else if written.eq_ignore_ascii_case("rlh") {
            Some(Self::Rlh)
        } else if written.eq_ignore_ascii_case("vw")
            || written.eq_ignore_ascii_case("dvw")
            || written.eq_ignore_ascii_case("svw")
            || written.eq_ignore_ascii_case("lvw")
            || written.eq_ignore_ascii_case("dvi")
        {
            Some(Self::ViewportWidth)
        } else if written.eq_ignore_ascii_case("vh")
            || written.eq_ignore_ascii_case("dvh")
            || written.eq_ignore_ascii_case("svh")
            || written.eq_ignore_ascii_case("lvh")
            || written.eq_ignore_ascii_case("dvb")
        {
            Some(Self::ViewportHeight)
        } else if written.eq_ignore_ascii_case("vmin") {
            Some(Self::ViewportShorter)
        } else if written.eq_ignore_ascii_case("vmax") {
            Some(Self::ViewportLonger)
        } else if written.eq_ignore_ascii_case("cqw") || written.eq_ignore_ascii_case("cqi") {
            Some(Self::ContainerWidth)
        } else if written.eq_ignore_ascii_case("cqh") || written.eq_ignore_ascii_case("cqb") {
            Some(Self::ContainerHeight)
        } else if written.eq_ignore_ascii_case("cqmin") {
            Some(Self::ContainerMin)
        } else if written.eq_ignore_ascii_case("cqmax") {
            Some(Self::ContainerMax)
        } else {
            None
        }
    }

    /// What `value` of this unit is worth in pixels on an element.
    fn pixels(self, value: f32, context: &Context) -> f32 {
        match self {
            Self::Em => value * context.font_size,
            Self::Ch => value * context.font_size * context.font_metrics.ch(),
            Self::Ex => value * context.font_size * context.font_metrics.ex(),
            Self::Lh => value * context.line_height,
            Self::Rem => value * context.root_font_size,
            Self::Rlh => value * context.root_line_height,
            Self::ViewportWidth => value * context.viewport.width / 100.0,
            Self::ViewportHeight => value * context.viewport.height / 100.0,
            Self::ViewportShorter => value * context.viewport.shorter() / 100.0,
            Self::ViewportLonger => value * context.viewport.longer() / 100.0,
            Self::ContainerWidth => value * context.container_width() / 100.0,
            Self::ContainerHeight => value * context.container_height() / 100.0,
            Self::ContainerMin => value * context.container_width().min(context.container_height()) / 100.0,
            Self::ContainerMax => value * context.container_width().max(context.container_height()) / 100.0,
        }
    }
}

/// Why a token stream could not be resolved against an element.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnitError {
    /// A length worked out to something that is not a finite pixel count.
    NotFinite,
}

/// The element-dependent units `css` uses, at any depth.
///
/// This is what a declaration is checked with where it is written: a value
/// that depends on the element cannot be read there.
pub(crate) fn dependencies(css: &str) -> UnitDependencies {
    lengths(css)
        .into_iter()
        .fold(UnitDependencies::default(), |found, length| found.with(length.unit))
}

/// `css` with every element-dependent unit rewritten as the pixel length it
/// stands for in `context`, and what that reading depended on.
pub(crate) fn resolve<'a>(css: &'a str, context: &Context) -> Result<(Cow<'a, str>, UnitDependencies), UnitError> {
    let found = lengths(css);
    if found.is_empty() {
        return Ok((Cow::Borrowed(css), UnitDependencies::default()));
    }
    let mut dependencies = UnitDependencies::default();
    let mut resolved = String::with_capacity(css.len());
    let mut written = 0;
    for length in found {
        let pixels = length.unit.pixels(length.value, context);
        if !pixels.is_finite() {
            return Err(UnitError::NotFinite);
        }
        dependencies = dependencies.with(length.unit);
        resolved.push_str(&css[written..length.span.start]);
        // A float writes itself as the shortest text that reads back as the
        // same number, so the rewritten stream says exactly what was measured.
        resolved.push_str(&pixels.to_string());
        resolved.push_str("px");
        written = length.span.end;
    }
    resolved.push_str(&css[written..]);
    Ok((Cow::Owned(resolved), dependencies))
}

/// One element-dependent length written in a token stream.
struct Length {
    /// The bytes the dimension token occupies.
    span: Range<usize>,
    /// The number written in front of the unit.
    value: f32,
    /// The unit it was written in.
    unit: Unit,
}

/// Every element-dependent length in `css`, at any depth, in source order.
fn lengths(css: &str) -> Vec<Length> {
    let mut parser = Parser::new(css);
    let mut found = Vec::new();
    scan_block(&mut parser, &mut found);
    found
}

fn scan_block(input: &mut Parser<'_>, found: &mut Vec<Length>) {
    loop {
        let start = input.position().byte_index();
        let Ok(token) = input.next_including_whitespace_and_comments().cloned() else {
            return;
        };
        match token {
            Token::Dimension { value, ref unit, .. } => {
                if let Some(unit) = Unit::named(unit) {
                    found.push(Length {
                        span: start..input.position().byte_index(),
                        value,
                        unit,
                    });
                }
            }
            Token::Function(_) | Token::ParenthesisBlock | Token::SquareBracketBlock | Token::CurlyBracketBlock => {
                let _ = input.parse_nested_block(|nested| -> Result<(), ParseError<()>> {
                    scan_block(nested, found);
                    Ok(())
                });
            }
            _ => {}
        }
    }
}

#[cfg(test)]
#[path = "tests/units/mod.rs"]
mod tests;

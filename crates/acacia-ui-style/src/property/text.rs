//! The value types of the text and font longhands.
//!
//! They are grouped here because they are one concern: what an author may
//! write about text, and what the shaper and the painter read back.

use serde::{Deserialize, Serialize};

use crate::units::FontUnitMetrics;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
    Justify,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TextAlignSpec {
    Left,
    Center,
    Right,
    Justify,
    #[default]
    Start,
    End,
}

impl TextAlignSpec {
    /// Resolve logical `start`/`end` against `direction` to physical alignment.
    pub fn resolve(self, direction: Direction) -> TextAlign {
        match self {
            Self::Start => match direction {
                Direction::Rtl => TextAlign::Right,
                Direction::Ltr => TextAlign::Left,
            },
            Self::End => match direction {
                Direction::Rtl => TextAlign::Left,
                Direction::Ltr => TextAlign::Right,
            },
            Self::Left => TextAlign::Left,
            Self::Center => TextAlign::Center,
            Self::Right => TextAlign::Right,
            Self::Justify => TextAlign::Justify,
        }
    }
}

/// CSS `unicode-bidi`: how inline elements interact with the Unicode Bidirectional Algorithm.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UnicodeBidi {
    #[default]
    Normal,
    Embed,
    Isolate,
    BidiOverride,
    IsolateOverride,
    Plaintext,
}

/// How white space in an element's text is collapsed and whether its lines
/// wrap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WhiteSpace {
    Normal,
    Nowrap,
    Pre,
    PreWrap,
    PreLine,
    BreakSpaces,
}

impl WhiteSpace {
    /// Whether a segment break in the source survives preparation as a forced
    /// line break instead of collapsing with the white space around it.
    pub fn preserves_breaks(self) -> bool {
        !matches!(self, Self::Normal | Self::Nowrap)
    }

    /// Whether a run of spaces and tabs is kept verbatim instead of collapsing
    /// to a single space.
    pub fn preserves_spaces(self) -> bool {
        matches!(self, Self::Pre | Self::PreWrap | Self::BreakSpaces)
    }

    /// Whether lines break to fit the available width.
    pub fn wraps(self) -> bool {
        !matches!(self, Self::Nowrap | Self::Pre)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum LineHeight {
    Normal,
    Number(f32),
    Px(f32),
    Percent(f32),
}

impl LineHeight {
    /// The line height in pixels of text `font_size` tall in the font whose
    /// metrics are `font`. `normal` is the font's ascent, descent and line gap
    /// (CSS Inline 3 § 2.1), or 1.2em when the font states none.
    pub fn resolve(self, font_size: f32, font: FontUnitMetrics) -> f32 {
        match self {
            Self::Normal => font_size * font.normal_line_height(),
            Self::Number(value) => font_size * value,
            Self::Px(value) => value,
            Self::Percent(value) => font_size * value / 100.0,
        }
    }

    /// Like [`Self::resolve`], snapping `normal`'s ascent, descent and line gap
    /// onto whole device pixels at `device_ratio` device pixels per layout pixel.
    pub fn resolve_on_device_pixels(self, font_size: f32, font: FontUnitMetrics, device_ratio: f32) -> f32 {
        let ratio = if device_ratio.is_finite() && device_ratio > 0.0 {
            device_ratio
        } else {
            1.0
        };
        match (self, font.ascent, font.descent) {
            (Self::Normal, Some(ascent), Some(descent)) => [ascent, descent, font.line_gap.unwrap_or(0.0)]
                .into_iter()
                .map(|em| (em * font_size * ratio).round() / ratio)
                .sum(),
            _ => self.resolve(font_size, font),
        }
    }
}

/// The `normal | <length>` value shared by CSS `letter-spacing`, which spaces
/// every shaped cluster, and CSS `word-spacing`, which spaces only the word
/// separators. The two properties differ in where the spacing lands, not in
/// what an author may write.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum TextSpacing {
    /// The font's own advances, with nothing added.
    Normal,
    /// A pixel length. Negative values tighten the text.
    Px(f32),
}

impl TextSpacing {
    /// The spacing to add at each affected boundary, in logical pixels.
    ///
    /// `normal` is zero spacing: this engine never redistributes spacing for
    /// justification, so `normal` and `0px` shape identically.
    pub fn resolve(self) -> f32 {
        match self {
            Self::Normal => 0.0,
            Self::Px(value) => value,
        }
    }
}

/// CSS `overflow-wrap`: whether a word too long for its line may be broken
/// rather than left to overflow.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum OverflowWrap {
    /// Break only where Unicode offers an opportunity. A word longer than the
    /// line overflows it.
    #[default]
    Normal,
    /// Break inside a word when it cannot fit a line of its own.
    BreakWord,
    /// The same breaking as `break-word`. The two differ only in intrinsic
    /// sizing, where `anywhere` lets the emergency breaks shrink a box's
    /// min-content width and `break-word` does not.
    Anywhere,
}

/// CSS `word-break`: how breaking works inside a word.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WordBreak {
    /// Unicode's opportunities as they come, which break between the
    /// characters of scripts written without spaces.
    #[default]
    Normal,
    /// Break between any two characters, whether or not the word would fit.
    BreakAll,
    /// Suppress the opportunities inside a word, so a script written without
    /// spaces breaks only where punctuation or a space allows it.
    KeepAll,
}

/// CSS `text-overflow`: how a line that does not fit its box ends.
///
/// This is a property of the block container, not of the text inside it, and
/// like CSS it is not inherited: a box states how its own lines end.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextOverflow {
    /// Keep every cluster. The box clips whatever hangs out of it, mid-glyph if
    /// that is where its edge falls.
    #[default]
    Clip,
    /// Replace the clusters that hang out of the box with a horizontal
    /// ellipsis, placed so that the ellipsis itself stays inside the box.
    Ellipsis,
}

/// CSS `text-decoration-line`: which rules a text draws through, under, and
/// over itself.
///
/// CSS writes this as `none | [underline || overline || line-through]`, so the
/// three combine freely and `none` is simply all of them off. It inherits here
/// even though CSS does not inherit it: CSS instead propagates a box's
/// decoration onto the text of its in-flow descendants, and because this engine
/// paints each text run with its own style, inheriting is what draws the
/// ancestor's rule across the descendants it covers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TextDecorationLine {
    pub underline: bool,
    pub overline: bool,
    pub line_through: bool,
}

impl TextDecorationLine {
    /// No rule at all, which is the initial value.
    pub const NONE: Self = Self {
        underline: false,
        overline: false,
        line_through: false,
    };

    /// Whether this value draws nothing.
    pub const fn is_none(self) -> bool {
        !self.underline && !self.overline && !self.line_through
    }
}

/// CSS `text-decoration-thickness`: how thick the rules are.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum TextDecorationThickness {
    /// The thickness the font states for the rule being drawn, which is the
    /// initial value and the reason a decoration follows the text it marks.
    #[default]
    Auto,
    /// A pixel length, which overrides the font for every rule alike.
    Px(f32),
}

impl TextDecorationThickness {
    /// The thickness to paint, given the one the font states for this rule.
    pub fn resolve(self, from_font: f32) -> f32 {
        match self {
            Self::Auto => from_font,
            Self::Px(value) => value,
        }
    }
}

/// CSS `text-decoration-style`: how one rule is drawn along its run.
///
/// The style changes the ink, never the placement: every one of these is drawn
/// from the same run the font placed, so a decoration marks the same text
/// whichever style it is drawn in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TextDecorationStyle {
    /// One unbroken rule, the initial value.
    #[default]
    Solid,
    /// Two rules a gap apart.
    Double,
    /// A row of square dots.
    Dotted,
    /// A row of dashes.
    Dashed,
    /// A rule that swings below its placement and back up to it.
    Wavy,
}

/// CSS `direction`: the base direction a paragraph of this element's text is
/// laid out in.
///
/// CSS `direction`: the base directional embedding of text (`ltr | rtl`).
///
/// Automatic paragraph direction (`dir="auto"`) maps in the user-agent
/// stylesheet to `unicode-bidi: plaintext`, and to the direction its text
/// gives the element through `:dir()`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Direction {
    /// Left to right, which is the CSS initial value.
    #[default]
    Ltr,
    /// Right to left, whatever the text says.
    Rtl,
}

/// CSS `text-transform`: the case an element's text is rendered in, whatever
/// case it was authored in.
///
/// The transform runs during preparation, so it is the transformed text that is
/// measured, broken into lines and painted, while selection and carets keep
/// reporting the authored source positions.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TextTransform {
    /// Render the text as authored, the initial value.
    #[default]
    None,
    /// Render every letter in upper case.
    Uppercase,
    /// Render every letter in lower case.
    Lowercase,
    /// Render the first letter of every word in upper case and leave the rest
    /// of each word as authored.
    Capitalize,
}

/// CSS `font-style`: the slant of the face an element's text is set in.
///
/// This is a font-selection attribute, so it is answered by the faces a family
/// registers: a family that ships a real italic is set in it, and one that
/// ships none has the slant synthesized by the shaper rather than being left
/// upright.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FontStyle {
    /// The upright face, the initial value.
    #[default]
    Normal,
    /// The italic face: a separate design, not a slanted upright.
    Italic,
    /// The oblique face: the upright design, slanted.
    Oblique,
}

/// CSS `text-shadow`: one copy of the glyphs, moved by an offset, softened by
/// a blur and drawn in one colour behind the text.
///
/// The grammar takes no list, so there is one shadow at most.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum TextShadow {
    /// No shadow, the initial value.
    #[default]
    None,
    /// A shadow `x` pixels right of and `y` pixels below the text, blurred by
    /// a radius of `blur` pixels, which is 0 for a hard shadow.
    Offset {
        x: f32,
        y: f32,
        blur: f32,
        color: super::ColorOrCurrent,
    },
}

impl TextShadow {
    /// The shadow as the drop shadow of the glyphs that cast it, when it is
    /// blurred.
    ///
    /// A blurred shadow is what `drop-shadow()` draws beneath a subtree, so
    /// it is drawn by the same effect, and its blur is a radius in the same
    /// sense. A hard shadow is `None`: it is the glyphs drawn again, which
    /// needs no layer.
    pub fn blurred(self) -> Option<super::DropShadow> {
        match self {
            Self::Offset { x, y, blur, color } if blur > 0.0 => Some(super::DropShadow {
                offset_x: x,
                offset_y: y,
                blur_radius: blur,
                color,
            }),
            _ => None,
        }
    }
}

/// How `text-fit` adjusts a text's font size to fit its box width.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TextFitMethod {
    /// Increase the font size up to the limit so the text fills the box.
    Grow,
    /// Decrease the font size down to the limit so the text fits in the box.
    Shrink,
}

/// CSS `text-fit`: `none | [grow | shrink] [consistent]? <percentage>?`.
///
/// A fitted text is shaped at a font size in half-pixel steps between its
/// authored `font-size` and the percentage limit (or the engine bound when
/// omitted) so no line is wider than its box. Its `font-size` still decides
/// what its `em` lengths measure.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum TextFit {
    /// The text is shaped at its `font-size`, the initial value.
    #[default]
    None,
    /// Fit the text by growing or shrinking from `font-size`.
    Fit {
        method: TextFitMethod,
        consistent: bool,
        limit_percent: Option<f32>,
    },
}

impl TextFit {
    /// Whether this value fits the font size against the box width.
    pub fn is_active(self) -> bool {
        !matches!(self, Self::None)
    }

    /// The inclusive `(min, max)` font-size range in pixels for fitting
    /// `font_size` inside `box_width`, or `None` when the text shapes directly
    /// at `font_size`.
    pub fn size_bounds(self, font_size: f32, box_width: f32) -> Option<(f32, f32)> {
        if font_size <= 0.0 || !font_size.is_finite() || !box_width.is_finite() {
            return Option::None;
        }
        match self {
            Self::None => Option::None,
            Self::Fit {
                method: TextFitMethod::Shrink,
                limit_percent,
                ..
            } => {
                let floor = 0.5_f32.min(font_size);
                let min = match limit_percent {
                    Some(pct) => (font_size * (pct / 100.0)).max(floor).min(font_size),
                    None => floor,
                };
                Some((min, font_size))
            }
            Self::Fit {
                method: TextFitMethod::Grow,
                limit_percent,
                ..
            } => {
                if box_width <= 0.0 {
                    return Option::None;
                }
                let max = match limit_percent {
                    Some(pct) => (font_size * (pct / 100.0)).max(font_size),
                    None => (box_width * 4.0).max(font_size),
                };
                Some((font_size, max))
            }
        }
    }
}

/// CSS `text-rendering`: whether glyphs favor pixel-grid bitmap rasterization
/// or resolution-independent geometric precision via SDF.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TextRendering {
    #[default]
    Auto,
    OptimizeSpeed,
    OptimizeLegibility,
    GeometricPrecision,
}

/// CSS `text-decoration-skip-ink`: whether underlines and overlines avoid glyph descenders.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TextDecorationSkipInk {
    #[default]
    Auto,
    None,
}

/// CSS `list-style-type`: marker style for list items.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ListStyleType {
    #[default]
    Disc,
    Circle,
    Square,
    Decimal,
    None,
    DisclosureClosed,
    DisclosureOpen,
}

/// CSS `list-style-position`: placement of list markers relative to the principal box.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ListStylePosition {
    #[default]
    Outside,
    Inside,
}

/// CSS `vertical-align`: inline-level or table-cell vertical alignment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum VerticalAlign {
    #[default]
    Baseline,
    Top,
    Middle,
    Bottom,
    Sub,
    Super,
    TextTop,
    TextBottom,
    Length(super::LengthPercentage),
}

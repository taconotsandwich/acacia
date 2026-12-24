//! The value types of the text and font longhands.
//!
//! They are grouped here because they are one concern: what an author may
//! write about text, and what the shaper and the painter read back.

use acacia_text::{Direction, FontUnitMetrics, TextAlign};
use serde::{Deserialize, Serialize};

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

/// CSS `-webkit-font-smoothing`: whether text glyphs rasterize with standard
/// antialiasing (`auto`, `antialiased`, `subpixel-antialiased`) or crisp 1-bit
/// pixel coverage (`none`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FontSmoothing {
    #[default]
    Auto,
    Antialiased,
    SubpixelAntialiased,
    None,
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

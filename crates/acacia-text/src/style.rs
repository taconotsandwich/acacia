//! Pure text, font, and decoration value types shared by shaping, layout,
//! stylesheets, and painting.

use acacia_core::Color;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
    Justify,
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

/// How white space in text is collapsed and whether its lines wrap.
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

/// CSS `text-decoration-line`: which rules a text draws through, under, and
/// over itself.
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

/// CSS `direction`: the base directional embedding of text (`ltr | rtl`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Direction {
    /// Left to right, which is the CSS initial value.
    #[default]
    Ltr,
    /// Right to left, whatever the text says.
    Rtl,
}

/// CSS `text-transform`: the case text is rendered in, whatever case it was
/// authored in.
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

/// CSS `font-style`: the slant of the face text is set in.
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

/// Style overrides applied to a range of shaped text. Each field is what was
/// declared for the range, or `None` when the run keeps the surrounding text
/// style (`text_decoration_color: None` uses `currentcolor`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RangeClass {
    pub color: Option<Color>,
    pub font_weight: Option<u16>,
    pub text_decoration_line: Option<TextDecorationLine>,
    pub text_decoration_color: Option<Color>,
    pub text_decoration_style: Option<TextDecorationStyle>,
    pub text_decoration_thickness: Option<TextDecorationThickness>,
}

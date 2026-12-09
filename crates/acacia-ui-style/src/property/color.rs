use acacia_core::Color;
use serde::{Deserialize, Serialize};

/// A colour a property takes, or the `currentcolor` keyword that defers to the
/// element's own `color`.
///
/// CSS spells this keyword inside `<color>` itself. Here it is one type every
/// property whose initial value is `currentcolor` stores, so the deferral is
/// resolved in one place instead of once per property.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum ColorOrCurrent {
    /// `currentcolor`: the value takes the colour its element's text paints in.
    #[default]
    CurrentColor,
    /// An explicit colour, which lets the value differ from that text.
    Color(Color),
}

impl ColorOrCurrent {
    /// The colour to paint in, given the colour the element's text paints in.
    pub fn resolve(self, current: Color) -> Color {
        match self {
            Self::CurrentColor => current,
            Self::Color(color) => color,
        }
    }
}

/// A colour that may defer to `auto`, which leaves the choice to the engine
/// (`scrollbar-*-color` and `accent-color`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum AutoColor {
    /// The engine's own colour.
    #[default]
    Auto,
    /// An authored colour.
    Color(Color),
}

impl AutoColor {
    /// The authored colour, or `None` where this is `auto`.
    pub fn authored(self) -> Option<Color> {
        match self {
            Self::Auto => None,
            Self::Color(color) => Some(color),
        }
    }
}

/// How an SVG path paints its fill or stroke: omitted (`none`), the element's
/// `color` (`currentcolor`), or an explicit colour.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum SvgPaint {
    /// `none`: paints nothing.
    #[default]
    None,
    /// `currentcolor`: takes the element's resolved `color`.
    CurrentColor,
    /// An explicit sRGB colour.
    Color(Color),
}

impl SvgPaint {
    /// The colour to paint with, given the element's resolved `color`.
    pub fn resolve(self, current: Color) -> Color {
        match self {
            Self::None => Color::CLEAR,
            Self::CurrentColor => current,
            Self::Color(color) => color,
        }
    }
}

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

/// `placeholder-color`: the colour a text field paints its placeholder in
/// while it holds no text.
///
/// `auto` keeps the engine's own hint, the field's text colour at reduced
/// alpha, so a field nobody styled still reads its placeholder as muted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum PlaceholderColor {
    /// The field's own text colour, muted by the engine.
    #[default]
    Auto,
    /// An authored colour, painted as written.
    Color(Color),
}

impl PlaceholderColor {
    /// The authored colour, or `None` where this is `auto`.
    pub fn authored(self) -> Option<Color> {
        match self {
            Self::Auto => None,
            Self::Color(color) => Some(color),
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

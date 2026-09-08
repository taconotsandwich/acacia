use serde::{Deserialize, Serialize};

use super::Color;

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

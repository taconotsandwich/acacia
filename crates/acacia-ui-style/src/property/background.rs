//! The value types of the background longhands.
//!
//! They are grouped here because they are one concern: where an element's
//! background image is placed, how large it is drawn, how it repeats, and which
//! of the element's boxes it fills. The colour behind them is a plain `Color`
//! and belongs with the other colour values.

use serde::{Deserialize, Serialize};

use super::LengthPercentage;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum BackgroundSizeValue {
    Auto,
    Length(LengthPercentage),
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum BackgroundSize {
    Explicit {
        width: BackgroundSizeValue,
        height: BackgroundSizeValue,
    },
    Cover,
    Contain,
}

impl Default for BackgroundSize {
    fn default() -> Self {
        Self::Explicit {
            width: BackgroundSizeValue::Auto,
            height: BackgroundSizeValue::Auto,
        }
    }
}

/// A single axis of `background-position`.
///
/// `Offset` follows the CSS percentage rule and resolves percentages against
/// the space left after sizing the image. `Start` and `End` represent explicit
/// edge-offset syntax such as `left 12px` and `bottom 10%`; their percentages
/// resolve against the background positioning area.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum BackgroundPositionAxis {
    Offset(LengthPercentage),
    Start(LengthPercentage),
    End(LengthPercentage),
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BackgroundPosition {
    pub x: BackgroundPositionAxis,
    pub y: BackgroundPositionAxis,
}

impl BackgroundPosition {
    /// `50% 50%`: the initial value of `object-position`, which centres a
    /// replaced image in whatever space its fit leaves over.
    pub const CENTER: Self = Self {
        x: BackgroundPositionAxis::Offset(LengthPercentage::Percent(50.0)),
        y: BackgroundPositionAxis::Offset(LengthPercentage::Percent(50.0)),
    };
}

impl Default for BackgroundPosition {
    fn default() -> Self {
        Self {
            x: BackgroundPositionAxis::Offset(LengthPercentage::Percent(0.0)),
            y: BackgroundPositionAxis::Offset(LengthPercentage::Percent(0.0)),
        }
    }
}

/// One of the three boxes CSS gives every element, named by `background-clip`
/// as the area the element's background paints inside.
///
/// The background is painted, not scissored, into this box: the colour is one
/// rounded rect and the image is one quad, so the box *is* the clip and the
/// rounded corners survive it. A scissor is axis-aligned and would square them
/// off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BackgroundBox {
    /// Out to the outer edge of the border: the CSS initial value, and the
    /// whole box every background painted before clipping existed.
    #[default]
    BorderBox,
    /// Inside the border, so a translucent border shows what is behind the
    /// element rather than the element's own background.
    PaddingBox,
    /// Inside the padding as well, so the background reaches only as far as the
    /// content does.
    ContentBox,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BackgroundRepeatStyle {
    Repeat,
    NoRepeat,
    Space,
    Round,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackgroundRepeat {
    pub x: BackgroundRepeatStyle,
    pub y: BackgroundRepeatStyle,
}

impl Default for BackgroundRepeat {
    fn default() -> Self {
        Self {
            x: BackgroundRepeatStyle::Repeat,
            y: BackgroundRepeatStyle::Repeat,
        }
    }
}

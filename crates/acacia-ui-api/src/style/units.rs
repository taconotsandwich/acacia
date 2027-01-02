//! Dimensional style payloads: lengths, angles, durations, and the fixed
//! side/corner orders built from them.

ui_enum! {
    /// Unit a [`UILengthPercentage`] is expressed in.
    #[derive(serde::Serialize, serde::Deserialize)]
    #[non_exhaustive]
    pub enum UILengthPercentageUnit {
        /// Logical pixels.
        Px = 0,
        /// Percentage of the resolved reference length.
        Percent = 1,
        /// Multiple of the element font size.
        Em = 2,
        /// Multiple of the root font size.
        Rem = 3,
        /// Percentage of viewport width.
        Vw = 4,
        /// Percentage of viewport height.
        Vh = 5,
        /// Percentage of the smaller viewport axis.
        Vmin = 6,
        /// Percentage of the larger viewport axis.
        Vmax = 7,
    }
}

/// A finite length or percentage in one explicit unit.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct UILengthPercentage {
    /// Magnitude in `unit`.
    pub value: f32,
    /// Unit the magnitude is expressed in.
    pub unit: UILengthPercentageUnit,
}

impl UILengthPercentage {
    /// Zero logical pixels.
    pub const ZERO: Self = Self::px(0.0);

    /// A length in logical pixels.
    pub const fn px(value: f32) -> Self {
        Self {
            value,
            unit: UILengthPercentageUnit::Px,
        }
    }

    /// A percentage of the resolved reference length.
    pub const fn percent(value: f32) -> Self {
        Self {
            value,
            unit: UILengthPercentageUnit::Percent,
        }
    }

    /// Project a pixel or percentage length into `acacia-value`'s canonical [`Length`](acacia_value::Length).
    pub const fn to_value_length(self) -> Option<acacia_value::Length> {
        match self.unit {
            UILengthPercentageUnit::Px => Some(acacia_value::Length::px(self.value)),
            UILengthPercentageUnit::Percent => Some(acacia_value::Length::percent(self.value)),
            _ => None,
        }
    }

    /// Construct a [`UILengthPercentage`] from `acacia-value`'s canonical [`Length`](acacia_value::Length).
    pub const fn from_value_length(length: acacia_value::Length) -> Self {
        match length.unit {
            acacia_value::LengthUnit::Px => Self::px(length.value),
            acacia_value::LengthUnit::Percent => Self::percent(length.value),
        }
    }
}

/// A finite angle in radians.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct UIAngle {
    /// Angle in radians.
    pub radians: f32,
}

impl UIAngle {
    /// The zero angle.
    pub const ZERO: Self = Self { radians: 0.0 };

    /// An angle in radians.
    pub const fn radians(radians: f32) -> Self {
        Self { radians }
    }
}

/// A finite duration in seconds.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct UIDuration {
    /// Duration in seconds.
    pub seconds: f32,
}

impl UIDuration {
    /// The zero duration.
    pub const ZERO: Self = Self { seconds: 0.0 };

    /// A duration in seconds.
    pub const fn seconds(seconds: f32) -> Self {
        Self { seconds }
    }
}

/// A two-axis position expressed in lengths or percentages.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct UIPosition2 {
    /// Horizontal component.
    pub x: UILengthPercentage,
    /// Vertical component.
    pub y: UILengthPercentage,
}

impl UIPosition2 {
    /// The origin.
    pub const ZERO: Self = Self {
        x: UILengthPercentage::ZERO,
        y: UILengthPercentage::ZERO,
    };

    /// A position from its two components.
    pub const fn new(x: UILengthPercentage, y: UILengthPercentage) -> Self {
        Self { x, y }
    }
}

/// The four physical sides, in fixed top/right/bottom/left order.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct UIEdgeSizes {
    /// Top side.
    pub top: UILengthPercentage,
    /// Right side.
    pub right: UILengthPercentage,
    /// Bottom side.
    pub bottom: UILengthPercentage,
    /// Left side.
    pub left: UILengthPercentage,
}

impl UIEdgeSizes {
    /// All four sides at zero.
    pub const ZERO: Self = Self {
        top: UILengthPercentage::ZERO,
        right: UILengthPercentage::ZERO,
        bottom: UILengthPercentage::ZERO,
        left: UILengthPercentage::ZERO,
    };
}

/// The four physical corners, in fixed clockwise order from top left.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct UICornerRadii {
    /// Top left radius.
    pub top_left: UIPosition2,
    /// Top right radius.
    pub top_right: UIPosition2,
    /// Bottom right radius.
    pub bottom_right: UIPosition2,
    /// Bottom left radius.
    pub bottom_left: UIPosition2,
}

impl UICornerRadii {
    /// All four corners at zero.
    pub const ZERO: Self = Self {
        top_left: UIPosition2::ZERO,
        top_right: UIPosition2::ZERO,
        bottom_right: UIPosition2::ZERO,
        bottom_left: UIPosition2::ZERO,
    };
}

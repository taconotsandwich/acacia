//! Dimensional style payloads: lengths, angles, durations, and the fixed
//! side/corner orders built from them.

crate::abi_enum! {
    /// Unit a [`UiLengthPercentage`] is expressed in.
    pub enum UiLengthPercentageUnit {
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

crate::abi_record! {
    /// A finite length or percentage in one explicit unit.
    pub struct UiLengthPercentage {
        /// Magnitude in `unit`.
        pub value: f32,
        /// Unit the magnitude is expressed in.
        pub unit: UiLengthPercentageUnit,
    }
}

impl UiLengthPercentage {
    /// Zero logical pixels.
    pub const ZERO: Self = Self::px(0.0);

    /// A length in logical pixels.
    pub const fn px(value: f32) -> Self {
        Self {
            value,
            unit: UiLengthPercentageUnit::Px,
        }
    }

    /// A percentage of the resolved reference length.
    pub const fn percent(value: f32) -> Self {
        Self {
            value,
            unit: UiLengthPercentageUnit::Percent,
        }
    }

    /// Project a pixel or percentage length into `acacia-value`'s canonical [`Length`](acacia_value::Length).
    ///
    /// Relative CSS units (`em`, `rem`, viewport units) return `None` until layout resolves them.
    pub const fn to_value_length(self) -> Option<acacia_value::Length> {
        match self.unit {
            UiLengthPercentageUnit::Px => Some(acacia_value::Length::px(self.value)),
            UiLengthPercentageUnit::Percent => Some(acacia_value::Length::percent(self.value)),
            _ => None,
        }
    }

    /// Construct a [`UiLengthPercentage`] from `acacia-value`'s canonical [`Length`](acacia_value::Length).
    pub const fn from_value_length(length: acacia_value::Length) -> Self {
        match length.unit {
            acacia_value::LengthUnit::Px => Self::px(length.value),
            acacia_value::LengthUnit::Percent => Self::percent(length.value),
        }
    }
}

crate::abi_record! {
    /// A finite angle in radians.
    pub struct UiAngle {
        /// Angle in radians.
        pub radians: f32,
    }
}

impl UiAngle {
    /// The zero angle.
    pub const ZERO: Self = Self { radians: 0.0 };

    /// An angle in radians.
    pub const fn radians(radians: f32) -> Self {
        Self { radians }
    }
}

crate::abi_record! {
    /// A finite duration in seconds.
    pub struct UiDuration {
        /// Duration in seconds.
        pub seconds: f32,
    }
}

impl UiDuration {
    /// The zero duration.
    pub const ZERO: Self = Self { seconds: 0.0 };

    /// A duration in seconds.
    pub const fn seconds(seconds: f32) -> Self {
        Self { seconds }
    }
}

crate::abi_record! {
    /// A two-axis position expressed in lengths or percentages.
    pub struct UiPosition2 {
        /// Horizontal component.
        pub x: UiLengthPercentage,
        /// Vertical component.
        pub y: UiLengthPercentage,
    }
}

impl UiPosition2 {
    /// The origin.
    pub const ZERO: Self = Self {
        x: UiLengthPercentage::ZERO,
        y: UiLengthPercentage::ZERO,
    };

    /// A position from its two components.
    pub const fn new(x: UiLengthPercentage, y: UiLengthPercentage) -> Self {
        Self { x, y }
    }
}

crate::abi_record! {
    /// The four physical sides, in fixed top/right/bottom/left order.
    pub struct UiEdgeSizes {
        /// Top side.
        pub top: UiLengthPercentage,
        /// Right side.
        pub right: UiLengthPercentage,
        /// Bottom side.
        pub bottom: UiLengthPercentage,
        /// Left side.
        pub left: UiLengthPercentage,
    }
}

impl UiEdgeSizes {
    /// All four sides at zero.
    pub const ZERO: Self = Self {
        top: UiLengthPercentage::ZERO,
        right: UiLengthPercentage::ZERO,
        bottom: UiLengthPercentage::ZERO,
        left: UiLengthPercentage::ZERO,
    };
}

crate::abi_record! {
    /// The four physical corners, in fixed clockwise order from top left.
    pub struct UiCornerRadii {
        /// Top left radius.
        pub top_left: UiPosition2,
        /// Top right radius.
        pub top_right: UiPosition2,
        /// Bottom right radius.
        pub bottom_right: UiPosition2,
        /// Bottom left radius.
        pub bottom_left: UiPosition2,
    }
}

impl UiCornerRadii {
    /// All four corners at zero.
    pub const ZERO: Self = Self {
        top_left: UiPosition2::ZERO,
        top_right: UiPosition2::ZERO,
        bottom_right: UiPosition2::ZERO,
        bottom_left: UiPosition2::ZERO,
    };
}

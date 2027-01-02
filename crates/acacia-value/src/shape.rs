use core::fmt;
use serde::{Deserialize, Serialize};

/// Canonical fixed shape set for dynamic engine and authoring values.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueShape {
    Bool = 0,
    Int = 1,
    Float = 2,
    Vec2 = 3,
    Vec3 = 4,
    Vec4 = 5,
    Quat = 6,
    Color = 7,
    Length = 8,
    Asset = 9,
    Id = 10,
    String = 11,
    List = 12,
}

impl ValueShape {
    /// All canonical value shapes in declaration order.
    pub const ALL: &'static [Self] = &[
        Self::Bool,
        Self::Int,
        Self::Float,
        Self::Vec2,
        Self::Vec3,
        Self::Vec4,
        Self::Quat,
        Self::Color,
        Self::Length,
        Self::Asset,
        Self::Id,
        Self::String,
        Self::List,
    ];

    /// Whether this shape has a continuous interpolation rule (`lerp`, `slerp`, or linear-light blend).
    pub const fn is_continuous(self) -> bool {
        matches!(
            self,
            Self::Float | Self::Vec2 | Self::Vec3 | Self::Vec4 | Self::Quat | Self::Color | Self::Length
        )
    }

    /// Whether this shape steps discretely rather than blending continuously.
    pub const fn is_discrete(self) -> bool {
        !self.is_continuous()
    }

    /// Canonical snake_case identifier for this shape.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Bool => "bool",
            Self::Int => "int",
            Self::Float => "float",
            Self::Vec2 => "vec2",
            Self::Vec3 => "vec3",
            Self::Vec4 => "vec4",
            Self::Quat => "quat",
            Self::Color => "color",
            Self::Length => "length",
            Self::Asset => "asset",
            Self::Id => "id",
            Self::String => "string",
            Self::List => "list",
        }
    }
}

impl fmt::Display for ValueShape {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Measurement unit for a [`Length`] value.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LengthUnit {
    #[default]
    Px,
    Percent,
}

impl LengthUnit {
    /// Canonical snake_case identifier for this unit.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Px => "px",
            Self::Percent => "percent",
        }
    }
}

impl fmt::Display for LengthUnit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Scalar length paired with its [`LengthUnit`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Length {
    pub value: f32,
    pub unit: LengthUnit,
}

impl Length {
    /// Construct a length with an explicit value and unit.
    pub const fn new(value: f32, unit: LengthUnit) -> Self {
        Self { value, unit }
    }

    /// Construct a pixel length.
    pub const fn px(value: f32) -> Self {
        Self::new(value, LengthUnit::Px)
    }

    /// Construct a percentage length.
    pub const fn percent(value: f32) -> Self {
        Self::new(value, LengthUnit::Percent)
    }

    /// Whether the scalar magnitude is finite.
    pub const fn is_finite(self) -> bool {
        self.value.is_finite()
    }
}

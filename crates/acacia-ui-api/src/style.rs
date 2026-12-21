//! Shared style primitives: dimensional units, paint/blend enums, property
//! value kinds, and text ranges.

mod units;

pub use units::{
    UIAngle, UICornerRadii, UIDuration, UIEdgeSizes, UILengthPercentage, UILengthPercentageUnit, UIPosition2,
};

/// How an element subtree or layer composites onto its backdrop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash, serde::Serialize, serde::Deserialize)]
pub enum UIBlendMode {
    /// Lay the subtree over the backdrop.
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
    PlusLighter,
}

impl UIBlendMode {
    /// Whether the composite reads a copy of what lies behind the layer.
    pub fn reads_backdrop(self) -> bool {
        !matches!(
            self,
            Self::Normal | Self::Multiply | Self::Screen | Self::Darken | Self::Lighten | Self::PlusLighter
        )
    }

    /// The number the composite shader knows this mode by.
    pub fn shader_code(self) -> f32 {
        f32::from(self as u8)
    }
}

ui_enum! {
    /// Shape of a radial gradient.
    #[derive(Default, serde::Serialize, serde::Deserialize)]
    pub enum UIRadialGradientShape {
        /// A circle.
        Circle = 0,
        /// An ellipse.
        #[default]
        Ellipse = 1,
    }
}

ui_enum! {
    /// How a polygon clip or vector path decides which points are inside.
    #[derive(Default, serde::Serialize, serde::Deserialize)]
    pub enum UIFillRule {
        /// Nonzero winding.
        #[default]
        NonZero = 0,
        /// Even-odd winding.
        EvenOdd = 1,
    }
}

/// How a CSS background image tiles along one axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum UIBackgroundRepeatStyle {
    Repeat,
    NoRepeat,
    Space,
    Round,
}

/// How a replaced element's own image is sized inside its box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum UIObjectFit {
    /// Stretch to the box, ignoring the source's own proportions.
    #[default]
    Fill,
    /// The largest box with the source's proportions that fits inside.
    Contain,
    /// The smallest box with the source's proportions that covers the box.
    Cover,
    /// The source's own pixel size, neither scaled up nor down.
    None,
    /// Whichever of `None` and `Contain` makes the image smaller.
    ScaleDown,
}

/// How an image batch filters the texels it samples.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum UIImageSampler {
    /// Linear filtering.
    #[default]
    Smooth,
    /// Nearest-texel filtering, so an enlarged image shows square pixels.
    Pixelated,
}

impl UIImageSampler {
    /// The two policies in the order the per-source bind groups are stored in.
    pub const ALL: [Self; 2] = [Self::Smooth, Self::Pixelated];

    /// This policy's index into a source's bind groups.
    pub fn index(self) -> usize {
        match self {
            Self::Smooth => 0,
            Self::Pixelated => 1,
        }
    }
}

/// A span of an element's text with UTF-8 byte offsets and an optional class name.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct UITextRange {
    /// Where the span starts in UTF-8 bytes.
    pub start: u32,
    /// Where the span ends in UTF-8 bytes.
    pub end: u32,
    /// Stylesheet class applied to the span, or empty when unnamed.
    pub class: String,
}

impl UITextRange {
    /// Construct a styled text span over UTF-8 byte offsets `[start, end)`.
    pub fn new(start: u32, end: u32, class: impl Into<String>) -> Self {
        Self {
            start,
            end,
            class: class.into(),
        }
    }
}

ui_enum! {
    /// Accepted value kinds declared by the CSS longhand and element-state property tables.
    pub enum UIPropertyValueKind {
        Keyword = 0,
        Boolean = 1,
        Integer = 2,
        Number = 3,
        LengthPercentage = 4,
        Angle = 5,
        Duration = 6,
        Color = 7,
        AssetId = 8,
        String = 9,
        Position2 = 10,
        TrackList = 11,
        TransformList = 12,
        ShadowList = 13,
        Gradient = 14,
        ClipPath = 15,
        FilterList = 16,
        TimingFunctionList = 17,
        PropertyIdList = 18,
        AnimationNameList = 19,
        CollectionKey = 20,
        CollectionKeyList = 21,
        Rect = 22,
        Range = 23,
        RangeList = 24,
        Vec2 = 25,
        Vec3 = 26,
        Vec4 = 27,
    }
}

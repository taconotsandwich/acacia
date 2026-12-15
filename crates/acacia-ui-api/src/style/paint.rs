//! Painted style payloads: shadows, gradients, and clip shapes.

use crate::abi::{AbiDecodeError, AbiPayload4, UIBool};
use crate::arena::UISliceRef;
use crate::option::UIOptionLengthPercentage;

use super::units::{UIAngle, UICornerRadii, UIEdgeSizes, UILengthPercentage, UIPosition2};

crate::abi_record! {
    /// One box shadow. A shadow list preserves authored order.
    pub struct UIShadow {
        /// Horizontal offset.
        pub offset_x: UILengthPercentage,
        /// Vertical offset.
        pub offset_y: UILengthPercentage,
        /// Blur radius.
        pub blur: UILengthPercentage,
        /// Spread radius.
        pub spread: UILengthPercentage,
        /// Linear RGBA color.
        pub color: [f32; 4],
        /// One when the shadow is drawn inside the border box.
        pub inset: UIBool,
    }
}

crate::abi_enum! {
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

crate::abi_record! {
    /// Geometry of a radial gradient.
    pub struct UIGradientRadial {
        /// Gradient shape.
        pub shape: UIRadialGradientShape,
        /// Gradient center.
        pub position: UIPosition2,
    }
}

crate::abi_record! {
    /// Geometry of a conic gradient.
    pub struct UIGradientConic {
        /// Where the color line starts, clockwise from up.
        pub from: UIAngle,
        /// Gradient center.
        pub position: UIPosition2,
    }
}

crate::abi_union! {
    /// Where a gradient's color line runs.
    pub struct UIGradientGeometry {
        /// Which gradient geometry is active.
        kind: UIGradientKind,
        /// Decoded gradient geometry.
        data: UIGradientGeometryData,
        payload: AbiPayload4<20>,
        variants {
            /// A linear gradient along an angle.
            Linear = 0 (angle: UIAngle),
            /// A radial gradient around a center.
            Radial = 1 (radial: UIGradientRadial),
            /// A conic gradient sweeping around a center. Its stops are
            /// percentages of one turn.
            Conic = 2 (conic: UIGradientConic),
        }
    }
}

crate::abi_record! {
    /// One gradient color stop.
    pub struct UIGradientStop {
        /// Linear RGBA color.
        pub color: [f32; 4],
        /// Position along the color line; absent stops are distributed evenly.
        pub position: UIOptionLengthPercentage,
    }
}

crate::abi_record! {
    /// A gradient: one geometry and at least two ordered color stops.
    pub struct UIGradient {
        /// Where the color line runs.
        pub geometry: UIGradientGeometry,
        /// Ordered color stops in the owning message arena.
        pub stops: UISliceRef<UIGradientStop>,
    }
    validate(this) {
        if this.stops.count() < 2 {
            return Err(AbiDecodeError::OutOfRange {
                record: "UIGradient",
                field: "stops",
            });
        }
    }
}

crate::abi_enum! {
    /// How a polygon clip decides which points are inside.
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
///
/// `Fill` is what every image in this engine drew before fitting existed, so a
/// document that says nothing about fitting keeps the geometry it had.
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

crate::abi_record! {
    /// An inset rectangle clip.
    pub struct UIClipInset {
        /// Inset from each physical side.
        pub edges: UIEdgeSizes,
        /// Corner radii of the inset rectangle.
        pub radii: UICornerRadii,
    }
}

crate::abi_record! {
    /// A circular clip.
    pub struct UIClipCircle {
        /// Circle radius.
        pub radius: UILengthPercentage,
        /// Circle center.
        pub position: UIPosition2,
    }
}

crate::abi_record! {
    /// An elliptical clip.
    pub struct UIClipEllipse {
        /// Horizontal and vertical radii.
        pub radii: UIPosition2,
        /// Ellipse center.
        pub position: UIPosition2,
    }
}

crate::abi_record! {
    /// A polygonal clip.
    pub struct UIClipPolygon {
        /// Ordered points in the owning message arena.
        pub points: UISliceRef<UIPosition2>,
        /// How the interior is determined.
        pub fill_rule: UIFillRule,
    }
}

crate::abi_union! {
    /// The shape an element's painted content is clipped to.
    pub struct UIClipPath {
        /// Which clip shape is active.
        kind: UIClipPathKind,
        /// Decoded clip shape.
        data: UIClipPathData,
        payload: AbiPayload4<96>,
        variants {
            /// No clip.
            None = 0,
            /// An inset rectangle.
            Inset = 1 (inset: UIClipInset),
            /// A circle.
            Circle = 2 (circle: UIClipCircle),
            /// An ellipse.
            Ellipse = 3 (ellipse: UIClipEllipse),
            /// A polygon.
            Polygon = 4 (polygon: UIClipPolygon),
        }
    }
}

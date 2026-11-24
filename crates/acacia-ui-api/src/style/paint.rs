//! Painted style payloads: shadows, gradients, and clip shapes.

use crate::abi::{AbiError, AbiPayload4, UiBool};
use crate::arena::UiSliceRef;
use crate::option::UiOptionLengthPercentage;

use super::units::{UiAngle, UiCornerRadii, UiEdgeSizes, UiLengthPercentage, UiPosition2};

crate::abi_record! {
    /// One box shadow. A shadow list preserves authored order.
    pub struct UiShadow {
        /// Horizontal offset.
        pub offset_x: UiLengthPercentage,
        /// Vertical offset.
        pub offset_y: UiLengthPercentage,
        /// Blur radius.
        pub blur: UiLengthPercentage,
        /// Spread radius.
        pub spread: UiLengthPercentage,
        /// Linear RGBA color.
        pub color: [f32; 4],
        /// One when the shadow is drawn inside the border box.
        pub inset: UiBool,
    }
}

crate::abi_enum! {
    /// Shape of a radial gradient.
    pub enum UiRadialGradientShape {
        /// A circle.
        Circle = 0,
        /// An ellipse.
        Ellipse = 1,
    }
}

crate::abi_record! {
    /// Geometry of a radial gradient.
    pub struct UiGradientRadial {
        /// Gradient shape.
        pub shape: UiRadialGradientShape,
        /// Gradient center.
        pub position: UiPosition2,
    }
}

crate::abi_record! {
    /// Geometry of a conic gradient.
    pub struct UiGradientConic {
        /// Where the color line starts, clockwise from up.
        pub from: UiAngle,
        /// Gradient center.
        pub position: UiPosition2,
    }
}

crate::abi_union! {
    /// Where a gradient's color line runs.
    pub struct UiGradientGeometry {
        /// Which gradient geometry is active.
        kind: UiGradientKind,
        /// Decoded gradient geometry.
        data: UiGradientGeometryData,
        payload: AbiPayload4<20>,
        variants {
            /// A linear gradient along an angle.
            Linear = 0 (angle: UiAngle),
            /// A radial gradient around a center.
            Radial = 1 (radial: UiGradientRadial),
            /// A conic gradient sweeping around a center. Its stops are
            /// percentages of one turn.
            Conic = 2 (conic: UiGradientConic),
        }
    }
}

crate::abi_record! {
    /// One gradient color stop.
    pub struct UiGradientStop {
        /// Linear RGBA color.
        pub color: [f32; 4],
        /// Position along the color line; absent stops are distributed evenly.
        pub position: UiOptionLengthPercentage,
    }
}

crate::abi_record! {
    /// A gradient: one geometry and at least two ordered color stops.
    pub struct UiGradient {
        /// Where the color line runs.
        pub geometry: UiGradientGeometry,
        /// Ordered color stops in the owning message arena.
        pub stops: UiSliceRef<UiGradientStop>,
    }
    validate(this) {
        if this.stops.count() < 2 {
            return Err(AbiError::OutOfRange {
                record: "UiGradient",
                field: "stops",
            });
        }
    }
}

crate::abi_enum! {
    /// How a polygon clip decides which points are inside.
    pub enum UiFillRule {
        /// Nonzero winding.
        NonZero = 0,
        /// Even-odd winding.
        EvenOdd = 1,
    }
}

crate::abi_record! {
    /// An inset rectangle clip.
    pub struct UiClipInset {
        /// Inset from each physical side.
        pub edges: UiEdgeSizes,
        /// Corner radii of the inset rectangle.
        pub radii: UiCornerRadii,
    }
}

crate::abi_record! {
    /// A circular clip.
    pub struct UiClipCircle {
        /// Circle radius.
        pub radius: UiLengthPercentage,
        /// Circle center.
        pub position: UiPosition2,
    }
}

crate::abi_record! {
    /// An elliptical clip.
    pub struct UiClipEllipse {
        /// Horizontal and vertical radii.
        pub radii: UiPosition2,
        /// Ellipse center.
        pub position: UiPosition2,
    }
}

crate::abi_record! {
    /// A polygonal clip.
    pub struct UiClipPolygon {
        /// Ordered points in the owning message arena.
        pub points: UiSliceRef<UiPosition2>,
        /// How the interior is determined.
        pub fill_rule: UiFillRule,
    }
}

crate::abi_union! {
    /// The shape an element's painted content is clipped to.
    pub struct UiClipPath {
        /// Which clip shape is active.
        kind: UiClipPathKind,
        /// Decoded clip shape.
        data: UiClipPathData,
        payload: AbiPayload4<96>,
        variants {
            /// No clip.
            None = 0,
            /// An inset rectangle.
            Inset = 1 (inset: UiClipInset),
            /// A circle.
            Circle = 2 (circle: UiClipCircle),
            /// An ellipse.
            Ellipse = 3 (ellipse: UiClipEllipse),
            /// A polygon.
            Polygon = 4 (polygon: UiClipPolygon),
        }
    }
}

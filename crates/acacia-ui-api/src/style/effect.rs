//! Transform, filter, and timing payloads. Each list preserves authored order.

use crate::abi::{AbiError, AbiPayload4, UiBool};
use crate::arena::UiSliceRef;

use super::units::{UiLengthPercentage, UiPosition2};

crate::abi_record! {
    /// Per-axis scale factors.
    pub struct UiTransformScale {
        /// Horizontal factor.
        pub x: f32,
        /// Vertical factor.
        pub y: f32,
    }
}

crate::abi_record! {
    /// Scale factors along all three axes.
    pub struct UiTransformScale3d {
        /// Horizontal factor.
        pub x: f32,
        /// Vertical factor.
        pub y: f32,
        /// Depth factor.
        pub z: f32,
    }
}

crate::abi_record! {
    /// A turn about an axis through the origin, clockwise looking along it.
    pub struct UiTransformRotation3d {
        /// The axis's horizontal component.
        pub x: f32,
        /// The axis's vertical component.
        pub y: f32,
        /// The axis's depth component, towards the viewer.
        pub z: f32,
        /// The turn in radians.
        pub radians: f32,
    }
}

crate::abi_record! {
    /// A 4x4 matrix, column by column, the order CSS's `matrix3d()` writes it.
    pub struct UiTransformMatrix3d {
        /// The first column: where the x axis goes.
        pub column0: [f32; 4],
        /// The second column: where the y axis goes.
        pub column1: [f32; 4],
        /// The third column: where the z axis goes.
        pub column2: [f32; 4],
        /// The fourth column: the translation, and the perspective's `w`.
        pub column3: [f32; 4],
    }
}

crate::abi_union! {
    /// One transform operation.
    pub struct UiTransformOp {
        /// Which transform operation is active.
        kind: UiTransformOpKind,
        /// Decoded transform operation.
        data: UiTransformOpData,
        payload: AbiPayload4<64>,
        variants {
            /// Translation along both axes.
            Translate = 0 (offset: UiPosition2),
            /// Scale along both axes.
            Scale = 1 (factors: UiTransformScale),
            /// Rotation in radians.
            Rotate = 2 (radians: f32),
            /// Translation towards the viewer, in pixels.
            TranslateZ = 3 (distance: f32),
            /// Scale along all three axes.
            Scale3d = 4 (factors: UiTransformScale3d),
            /// Rotation about an axis.
            Rotate3d = 5 (rotation: UiTransformRotation3d),
            /// Perspective of an eye this many pixels in front of the plane.
            Perspective = 6 (distance: f32),
            /// A whole 4x4 matrix.
            Matrix3d = 7 (matrix: UiTransformMatrix3d),
        }
    }
}

crate::abi_record! {
    /// An ordered list of transform operations, applied left to right.
    pub struct UiTransformList {
        /// Operations in the owning message arena.
        pub operations: UiSliceRef<UiTransformOp>,
    }
}

crate::abi_record! {
    /// One drop shadow filter: a blurred, offset copy of the filtered alpha in
    /// one colour, drawn beneath it.
    pub struct UiDropShadow {
        /// Horizontal offset.
        pub offset_x: UiLengthPercentage,
        /// Vertical offset.
        pub offset_y: UiLengthPercentage,
        /// Blur radius, as a box shadow's.
        pub blur: UiLengthPercentage,
        /// RGBA color; unused when `current_color` is one.
        pub color: [f32; 4],
        /// One when the shadow takes the element's own `color`.
        pub current_color: UiBool,
    }
}

crate::abi_union! {
    /// One filter function.
    pub struct UiFilterItem {
        /// Which filter function is active.
        kind: UiFilterItemKind,
        /// Decoded filter function.
        data: UiFilterItemData,
        payload: AbiPayload4<44>,
        variants {
            /// Gaussian blur with an explicit radius.
            Blur = 0 (radius: UiLengthPercentage),
            /// Brightness multiplier.
            Brightness = 1 (amount: f32),
            /// Contrast multiplier.
            Contrast = 2 (amount: f32),
            /// Grayscale amount.
            Grayscale = 3 (amount: f32),
            /// Opacity multiplier.
            Opacity = 4 (amount: f32),
            /// Saturation multiplier.
            Saturate = 5 (amount: f32),
            /// Drop shadow beneath the filtered content.
            DropShadow = 6 (shadow: UiDropShadow),
        }
    }
}

crate::abi_record! {
    /// An ordered list of filter functions, applied in authored order.
    pub struct UiFilterList {
        /// Filter functions in the owning message arena.
        pub items: UiSliceRef<UiFilterItem>,
    }
}

crate::abi_enum! {
    /// Where a stepped timing function jumps.
    pub enum UiStepPosition {
        /// Jump at the start of each interval; authored `start` normalizes here.
        JumpStart = 0,
        /// Jump at the end of each interval; authored `end` normalizes here.
        JumpEnd = 1,
        /// Jump at neither end.
        JumpNone = 2,
        /// Jump at both ends.
        JumpBoth = 3,
    }
}

crate::abi_record! {
    /// A cubic Bezier easing curve's two control points.
    pub struct UiCubicBezier {
        /// First control point, horizontal.
        pub x1: f32,
        /// First control point, vertical.
        pub y1: f32,
        /// Second control point, horizontal.
        pub x2: f32,
        /// Second control point, vertical.
        pub y2: f32,
    }
}

crate::abi_record! {
    /// A stepped easing curve.
    pub struct UiSteps {
        /// Number of steps; always at least one.
        pub count: u32,
        /// Where each step jumps.
        pub position: UiStepPosition,
    }
    validate(this) {
        if this.count == 0 {
            return Err(AbiError::OutOfRange {
                record: "UiSteps",
                field: "count",
            });
        }
    }
}

crate::abi_union! {
    /// One easing curve.
    pub struct UiTimingFunction {
        /// Which easing curve is active.
        kind: UiTimingFunctionKind,
        /// Decoded easing curve.
        data: UiTimingFunctionData,
        payload: AbiPayload4<16>,
        variants {
            /// Constant rate.
            Linear = 0,
            /// The `ease` keyword curve.
            Ease = 1,
            /// The `ease-in` keyword curve.
            EaseIn = 2,
            /// The `ease-out` keyword curve.
            EaseOut = 3,
            /// The `ease-in-out` keyword curve.
            EaseInOut = 4,
            /// An explicit cubic Bezier curve.
            CubicBezier = 5 (curve: UiCubicBezier),
            /// A stepped curve.
            Steps = 6 (steps: UiSteps),
        }
    }
}

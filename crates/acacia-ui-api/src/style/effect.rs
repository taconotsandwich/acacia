//! Transform, filter, and timing payloads. Each list preserves authored order.

use crate::abi::{AbiDecodeError, AbiPayload4, UIBool};
use crate::arena::UISliceRef;

use super::units::{UILengthPercentage, UIPosition2};

crate::abi_record! {
    /// Per-axis scale factors.
    pub struct UITransformScale {
        /// Horizontal factor.
        pub x: f32,
        /// Vertical factor.
        pub y: f32,
    }
}

crate::abi_record! {
    /// Scale factors along all three axes.
    pub struct UITransformScale3d {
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
    pub struct UITransformRotation3d {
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
    pub struct UITransformMatrix3d {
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
    pub struct UITransformOp {
        /// Which transform operation is active.
        kind: UITransformOpKind,
        /// Decoded transform operation.
        data: UITransformOpData,
        payload: AbiPayload4<64>,
        variants {
            /// Translation along both axes.
            Translate = 0 (offset: UIPosition2),
            /// Scale along both axes.
            Scale = 1 (factors: UITransformScale),
            /// Rotation in radians.
            Rotate = 2 (radians: f32),
            /// Translation towards the viewer, in pixels.
            TranslateZ = 3 (distance: f32),
            /// Scale along all three axes.
            Scale3d = 4 (factors: UITransformScale3d),
            /// Rotation about an axis.
            Rotate3d = 5 (rotation: UITransformRotation3d),
            /// Perspective of an eye this many pixels in front of the plane.
            Perspective = 6 (distance: f32),
            /// A whole 4x4 matrix.
            Matrix3d = 7 (matrix: UITransformMatrix3d),
        }
    }
}

crate::abi_record! {
    /// An ordered list of transform operations, applied left to right.
    pub struct UITransformList {
        /// Operations in the owning message arena.
        pub operations: UISliceRef<UITransformOp>,
    }
}

crate::abi_record! {
    /// One drop shadow filter: a blurred, offset copy of the filtered alpha in
    /// one colour, drawn beneath it.
    pub struct UIDropShadow {
        /// Horizontal offset.
        pub offset_x: UILengthPercentage,
        /// Vertical offset.
        pub offset_y: UILengthPercentage,
        /// Blur radius, as a box shadow's.
        pub blur: UILengthPercentage,
        /// RGBA color; unused when `current_color` is one.
        pub color: [f32; 4],
        /// One when the shadow takes the element's own `color`.
        pub current_color: UIBool,
    }
}

crate::abi_union! {
    /// One filter function.
    pub struct UIFilterItem {
        /// Which filter function is active.
        kind: UIFilterItemKind,
        /// Decoded filter function.
        data: UIFilterItemData,
        payload: AbiPayload4<44>,
        variants {
            /// Gaussian blur with an explicit radius.
            Blur = 0 (radius: UILengthPercentage),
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
            DropShadow = 6 (shadow: UIDropShadow),
            /// Sepia tone amount in `[0, 1]`.
            Sepia = 7 (amount: f32),
            /// Color inversion amount in `[0, 1]`.
            Invert = 8 (amount: f32),
            /// Hue rotation angle in radians.
            HueRotate = 9 (radians: f32),
        }
    }
}

crate::abi_record! {
    /// An ordered list of filter functions, applied in authored order.
    pub struct UIFilterList {
        /// Filter functions in the owning message arena.
        pub items: UISliceRef<UIFilterItem>,
    }
}

/// How an element subtree or layer composites onto its backdrop.
///
/// The variants are the ones the compositing specification names, in its
/// order; what each one computes is that specification's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash, serde::Serialize, serde::Deserialize)]
pub enum UIBlendMode {
    /// Lay the subtree over the backdrop, which is what an unblended box does.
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
    ///
    /// Six modes are one blend state each, which the GPU computes against the
    /// target as it writes; every other mode needs the backdrop's colour in the
    /// shader, so the backdrop is drawn into a surface of its own.
    pub fn reads_backdrop(self) -> bool {
        !matches!(
            self,
            Self::Normal | Self::Multiply | Self::Screen | Self::Darken | Self::Lighten | Self::PlusLighter
        )
    }

    /// The number the composite shader knows this mode by: its place in the
    /// list above.
    pub fn shader_code(self) -> f32 {
        f32::from(self as u8)
    }
}

crate::abi_record! {
    /// Canonical wire-encoded easing function ([`acacia_curve::EaseWire`]).
    pub struct UIEase {
        /// Wire discriminant (`EaseWire::tag`).
        pub tag: u32,
        /// First packed parameter word (`EaseWire::a`).
        pub a: u32,
        /// Second packed parameter word (`EaseWire::b`).
        pub b: u32,
        /// Third packed parameter word (`EaseWire::c`).
        pub c: u32,
        /// Fourth packed parameter word (`EaseWire::d`).
        pub d: u32,
    }
    validate(this) {
        if acacia_curve::engine::ease_from_wire((*this).into()).is_err() {
            return Err(AbiDecodeError::OutOfRange {
                record: "UIEase",
                field: "tag",
            });
        }
    }
}

impl From<acacia_curve::Ease> for UIEase {
    fn from(ease: acacia_curve::Ease) -> Self {
        let wire = acacia_curve::engine::ease_to_wire(ease);
        Self {
            tag: wire.tag,
            a: wire.a,
            b: wire.b,
            c: wire.c,
            d: wire.d,
        }
    }
}

impl From<UIEase> for acacia_curve::EaseWire {
    fn from(wire: UIEase) -> Self {
        Self {
            tag: wire.tag,
            a: wire.a,
            b: wire.b,
            c: wire.c,
            d: wire.d,
        }
    }
}

impl TryFrom<UIEase> for acacia_curve::Ease {
    type Error = acacia_curve::CurveError;

    fn try_from(wire: UIEase) -> Result<Self, Self::Error> {
        acacia_curve::engine::ease_from_wire(wire.into())
    }
}

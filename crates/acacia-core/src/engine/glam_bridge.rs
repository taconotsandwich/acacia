//! The edge between the script maths types and glam, which engine code
//! computes with.
//!
//! The script types and their glam counterparts hold the same components in
//! the same order, and a matrix the same transform: the rows of a script
//! matrix, which row vectors multiply, are the columns of the glam one. A
//! conversion is at most a copy of the components.

use alloc::vec::Vec;

use glam::{Affine2, Affine3A, IVec2, IVec3, Mat4, Quat, Vec2, Vec3, Vec4};

use crate::{BVec2, BVec3, Matrix3x2, Matrix4x4, Quaternion, Vector2, Vector2Int, Vector3, Vector3Int, Vector4};

/// A script maths value that glam has a counterpart for.
pub trait ToGlam {
    /// The glam counterpart.
    type Glam;

    /// The same value as the glam counterpart.
    fn to_glam(self) -> Self::Glam;
}

/// A glam value that scripts have a counterpart for.
pub trait ToScript {
    /// The script counterpart.
    type Script;

    /// The same value as the script counterpart.
    fn to_script(self) -> Self::Script;
}

macro_rules! bridge {
    ($($script:ty, $glam:ty, |$to_glam:ident| $glam_value:expr, |$to_script:ident| $script_value:expr;)+) => {$(
        impl ToGlam for $script {
            type Glam = $glam;

            #[inline]
            fn to_glam(self) -> $glam {
                let $to_glam = self;
                $glam_value
            }
        }

        impl ToScript for $glam {
            type Script = $script;

            #[inline]
            fn to_script(self) -> $script {
                let $to_script = self;
                $script_value
            }
        }
    )+};
}

bridge! {
    Vector2, Vec2, |v| Vec2::new(v.x, v.y), |v| Vector2::new(v.x, v.y);
    Vector3, Vec3, |v| Vec3::new(v.x, v.y, v.z), |v| Vector3::new(v.x, v.y, v.z);
    Vector4, Vec4, |v| Vec4::new(v.x, v.y, v.z, v.w), |v| Vector4::from_array(v.to_array());
    Vector2Int, IVec2, |v| IVec2::new(v.x, v.y), |v| Vector2Int::new(v.x, v.y);
    Vector3Int, IVec3, |v| IVec3::new(v.x, v.y, v.z), |v| Vector3Int::new(v.x, v.y, v.z);
    BVec2, glam::BVec2, |v| glam::BVec2::new(v.x, v.y), |v| BVec2::new(v.x, v.y);
    BVec3, glam::BVec3, |v| glam::BVec3::new(v.x, v.y, v.z), |v| BVec3::new(v.x, v.y, v.z);
    Quaternion, Quat, |q| Quat::from_xyzw(q.x, q.y, q.z, q.w), |q| Quaternion::from_array(q.to_array());
    Matrix4x4, Mat4, |m| Mat4::from_cols_array(&m.to_array()), |m| Matrix4x4::from_array(m.to_cols_array());
    Matrix3x2, Affine2, |m| Affine2::from_cols_array(&m.to_array()), |m| Matrix3x2::from_array(m.to_cols_array());
}

impl ToScript for Affine3A {
    type Script = Matrix4x4;

    #[inline]
    fn to_script(self) -> Matrix4x4 {
        Mat4::from(self).to_script()
    }
}

impl<T: ToGlam> ToGlam for Option<T> {
    type Glam = Option<T::Glam>;

    #[inline]
    fn to_glam(self) -> Self::Glam {
        self.map(T::to_glam)
    }
}

impl<T: ToScript> ToScript for Option<T> {
    type Script = Option<T::Script>;

    #[inline]
    fn to_script(self) -> Self::Script {
        self.map(T::to_script)
    }
}

impl<A: ToGlam, B: ToGlam> ToGlam for (A, B) {
    type Glam = (A::Glam, B::Glam);

    #[inline]
    fn to_glam(self) -> Self::Glam {
        (self.0.to_glam(), self.1.to_glam())
    }
}

impl<A: ToScript, B: ToScript> ToScript for (A, B) {
    type Script = (A::Script, B::Script);

    #[inline]
    fn to_script(self) -> Self::Script {
        (self.0.to_script(), self.1.to_script())
    }
}

impl<T: ToGlam, const N: usize> ToGlam for [T; N] {
    type Glam = [T::Glam; N];

    #[inline]
    fn to_glam(self) -> Self::Glam {
        self.map(T::to_glam)
    }
}

impl<T: ToScript, const N: usize> ToScript for [T; N] {
    type Script = [T::Script; N];

    #[inline]
    fn to_script(self) -> Self::Script {
        self.map(T::to_script)
    }
}

impl<T: ToGlam> ToGlam for Vec<T> {
    type Glam = Vec<T::Glam>;

    #[inline]
    fn to_glam(self) -> Self::Glam {
        self.into_iter().map(T::to_glam).collect()
    }
}

impl<T: ToScript> ToScript for Vec<T> {
    type Script = Vec<T::Script>;

    #[inline]
    fn to_script(self) -> Self::Script {
        self.into_iter().map(T::to_script).collect()
    }
}

/// A script vector whose memory is that of its glam counterpart, so a slice
/// of one is a slice of the other.
///
/// # Safety
///
/// `Self` and `Self::Glam` have the same size, alignment and field layout, and
/// every bit pattern valid for one is valid for the other.
pub unsafe trait SameLayout: ToGlam {}

macro_rules! same_layout {
    ($($script:ty),+) => {$(
        const _: () = {
            type Glam = <$script as ToGlam>::Glam;
            assert!(size_of::<$script>() == size_of::<Glam>() && align_of::<$script>() == align_of::<Glam>());
        };

        // SAFETY: both are `repr(C)` structs of the same scalars in the same
        // order, which the size and alignment above and the layout test hold
        // glam to.
        unsafe impl SameLayout for $script {}
    )+};
}

same_layout!(Vector2, Vector3, Vector2Int, Vector3Int);

/// The same elements as their glam counterparts, without a copy.
#[inline]
pub fn glam_slice<T: SameLayout>(values: &[T]) -> &[T::Glam] {
    // SAFETY: `SameLayout` promises that every element is a valid `T::Glam`
    // at the same address, and the length and lifetime carry over.
    unsafe { core::slice::from_raw_parts(values.as_ptr().cast(), values.len()) }
}

/// The same elements as their script counterparts, without a copy.
#[inline]
pub fn script_slice<T: SameLayout>(values: &[T::Glam]) -> &[T] {
    // SAFETY: as in `glam_slice`, with the two types exchanged.
    unsafe { core::slice::from_raw_parts(values.as_ptr().cast(), values.len()) }
}

#[cfg(test)]
#[path = "../tests/glam_bridge.rs"]
mod tests;

/// A size that scripts give as whole numbers, which cannot be below zero: a
/// negative component counts as zero.
#[must_use]
pub const fn unsigned_size(size: Vector2Int) -> [u32; 2] {
    const fn side(value: i32) -> u32 {
        if value < 0 { 0 } else { value.unsigned_abs() }
    }
    [side(size.x), side(size.y)]
}

/// A size as scripts read it. A component above `i32::MAX` reads as `i32::MAX`.
#[must_use]
pub const fn script_size(size: [u32; 2]) -> Vector2Int {
    const fn side(value: u32) -> i32 {
        if value > i32::MAX.unsigned_abs() {
            i32::MAX
        } else {
            value.cast_signed()
        }
    }
    Vector2Int::new(side(size[0]), side(size[1]))
}

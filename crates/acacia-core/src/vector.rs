//! The floating-point vectors, the twins of `System.Numerics`' `Vector2`,
//! `Vector3` and `Vector4`.

use core::fmt;
use core::ops::{Add, AddAssign, Div, DivAssign, Mul, MulAssign, Neg, Sub, SubAssign};

use crate::tuple_serde::tuple_serde;
use crate::{Matrix3x2, Matrix4x4, Quaternion};

/// Implements what the three vectors share, component by component.
macro_rules! vector {
    ($ty:ident, $count:literal, $($field:ident),+) => {
        impl $ty {
            /// Every component 0.
            pub const ZERO: Self = Self::splat(0.0);
            /// Every component 1.
            pub const ONE: Self = Self::splat(1.0);

            /// Creates a vector from its components.
            pub const fn new($($field: f32),+) -> Self {
                Self { $($field),+ }
            }

            /// A vector with every component set to `value`.
            pub const fn splat(value: f32) -> Self {
                Self { $($field: value),+ }
            }

            /// The vector of `array`'s components, in order.
            pub const fn from_array(array: [f32; $count]) -> Self {
                let [$($field),+] = array;
                Self { $($field),+ }
            }

            /// The components, in order.
            pub const fn to_array(self) -> [f32; $count] {
                [$(self.$field),+]
            }

            /// Whether every component is neither infinite nor NaN.
            pub const fn is_finite(self) -> bool {
                $(self.$field.is_finite())&&+
            }

            /// The dot product of the two vectors.
            pub fn dot(self, other: Self) -> f32 {
                let product = self * other;
                sum([$(product.$field),+])
            }

            /// The length of the vector.
            pub fn length(self) -> f32 {
                libm::sqrtf(self.length_squared())
            }

            /// The squared length of the vector, cheaper than [`Self::length`].
            pub fn length_squared(self) -> f32 {
                self.dot(self)
            }

            /// The distance between the two points.
            pub fn distance(self, other: Self) -> f32 {
                (self - other).length()
            }

            /// The squared distance between the two points.
            pub fn distance_squared(self, other: Self) -> f32 {
                (self - other).length_squared()
            }

            /// The vector of length 1 in the same direction; not finite when the
            /// length is 0 or not finite.
            pub fn normalize(self) -> Self {
                self / self.length()
            }

            /// The absolute value of each component.
            pub fn abs(self) -> Self {
                Self { $($field: self.$field.abs()),+ }
            }

            /// The smaller of each pair of components.
            pub fn min(self, other: Self) -> Self {
                Self { $($field: self.$field.min(other.$field)),+ }
            }

            /// The larger of each pair of components.
            pub fn max(self, other: Self) -> Self {
                Self { $($field: self.$field.max(other.$field)),+ }
            }

            /// Each component held between those of `min` and `max`; `max` wins
            /// where `min` is the larger.
            pub fn clamp(self, min: Self, max: Self) -> Self {
                self.max(min).min(max)
            }

            /// The point `amount` of the way to `other`; `amount` is not clamped.
            pub fn lerp(self, other: Self, amount: f32) -> Self {
                self * (1.0 - amount) + other * amount
            }

            /// The square root of each component.
            pub fn square_root(self) -> Self {
                Self { $($field: libm::sqrtf(self.$field)),+ }
            }
        }

        impl fmt::Display for $ty {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                let mut separator = "<";
                for component in self.to_array() {
                    f.write_str(separator)?;
                    fmt::Display::fmt(&component, f)?;
                    separator = ", ";
                }
                f.write_str(">")
            }
        }

        impl From<[f32; $count]> for $ty {
            fn from(array: [f32; $count]) -> Self {
                Self::from_array(array)
            }
        }

        impl From<$ty> for [f32; $count] {
            fn from(value: $ty) -> Self {
                value.to_array()
            }
        }

        impl Add for $ty {
            type Output = Self;

            fn add(self, other: Self) -> Self {
                Self { $($field: self.$field + other.$field),+ }
            }
        }

        impl Sub for $ty {
            type Output = Self;

            fn sub(self, other: Self) -> Self {
                Self { $($field: self.$field - other.$field),+ }
            }
        }

        impl Mul for $ty {
            type Output = Self;

            fn mul(self, other: Self) -> Self {
                Self { $($field: self.$field * other.$field),+ }
            }
        }

        impl Div for $ty {
            type Output = Self;

            fn div(self, other: Self) -> Self {
                Self { $($field: self.$field / other.$field),+ }
            }
        }

        impl Mul<f32> for $ty {
            type Output = Self;

            fn mul(self, scale: f32) -> Self {
                self * Self::splat(scale)
            }
        }

        impl Mul<$ty> for f32 {
            type Output = $ty;

            fn mul(self, vector: $ty) -> $ty {
                vector * self
            }
        }

        impl Div<f32> for $ty {
            type Output = Self;

            fn div(self, divisor: f32) -> Self {
                self / Self::splat(divisor)
            }
        }

        impl Neg for $ty {
            type Output = Self;

            fn neg(self) -> Self {
                Self { $($field: -self.$field),+ }
            }
        }

        impl AddAssign for $ty {
            fn add_assign(&mut self, other: Self) {
                *self = *self + other;
            }
        }

        impl SubAssign for $ty {
            fn sub_assign(&mut self, other: Self) {
                *self = *self - other;
            }
        }

        impl MulAssign for $ty {
            fn mul_assign(&mut self, other: Self) {
                *self = *self * other;
            }
        }

        impl MulAssign<f32> for $ty {
            fn mul_assign(&mut self, scale: f32) {
                *self = *self * scale;
            }
        }

        impl DivAssign for $ty {
            fn div_assign(&mut self, other: Self) {
                *self = *self / other;
            }
        }

        impl DivAssign<f32> for $ty {
            fn div_assign(&mut self, divisor: f32) {
                *self = *self / divisor;
            }
        }

        tuple_serde!($ty, f32, $count);
    };
}

/// The components added from the first to the last.
fn sum<const N: usize>(components: [f32; N]) -> f32 {
    components.into_iter().reduce(Add::add).unwrap_or(0.0)
}

/// A vector of two floats.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vector2 {
    /// The first component.
    pub x: f32,
    /// The second component.
    pub y: f32,
}

/// A vector of three floats.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vector3 {
    /// The first component.
    pub x: f32,
    /// The second component.
    pub y: f32,
    /// The third component.
    pub z: f32,
}

/// A vector of four floats.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vector4 {
    /// The first component.
    pub x: f32,
    /// The second component.
    pub y: f32,
    /// The third component.
    pub z: f32,
    /// The fourth component.
    pub w: f32,
}

vector!(Vector2, 2, x, y);
vector!(Vector3, 3, x, y, z);
vector!(Vector4, 4, x, y, z, w);

impl Vector2 {
    /// The unit vector along x.
    pub const UNIT_X: Self = Self::new(1.0, 0.0);
    /// The unit vector along y.
    pub const UNIT_Y: Self = Self::new(0.0, 1.0);

    /// The z component of the 3D cross product: positive when `other` lies
    /// counterclockwise of this vector.
    pub fn cross(self, other: Self) -> f32 {
        self.x * other.y - self.y * other.x
    }

    /// The vector mirrored on the line whose unit normal is `normal`.
    pub fn reflect(self, normal: Self) -> Self {
        self - normal * (2.0 * self.dot(normal))
    }

    /// The point transformed by `matrix`, its translation included.
    pub fn transform(self, matrix: Matrix3x2) -> Self {
        self.transform_normal(matrix) + Self::new(matrix.m31, matrix.m32)
    }

    /// The direction transformed by `matrix`, which leaves its translation out.
    pub fn transform_normal(self, matrix: Matrix3x2) -> Self {
        Self::new(matrix.m11, matrix.m12) * self.x + Self::new(matrix.m21, matrix.m22) * self.y
    }
}

impl Vector3 {
    /// The unit vector along x.
    pub const UNIT_X: Self = Self::new(1.0, 0.0, 0.0);
    /// The unit vector along y.
    pub const UNIT_Y: Self = Self::new(0.0, 1.0, 0.0);
    /// The unit vector along z.
    pub const UNIT_Z: Self = Self::new(0.0, 0.0, 1.0);

    /// The vector with `xy` as its first two components.
    pub const fn from_xy(xy: Vector2, z: f32) -> Self {
        Self::new(xy.x, xy.y, z)
    }

    /// The first two components.
    pub const fn as_vector2(self) -> Vector2 {
        Vector2::new(self.x, self.y)
    }

    /// The cross product of the two vectors.
    pub fn cross(self, other: Self) -> Self {
        Self::new(
            self.y * other.z - self.z * other.y,
            self.z * other.x - self.x * other.z,
            self.x * other.y - self.y * other.x,
        )
    }

    /// The vector mirrored on the plane whose unit normal is `normal`.
    pub fn reflect(self, normal: Self) -> Self {
        self - normal * (2.0 * self.dot(normal))
    }

    /// The point transformed by `matrix`, its translation included. The result
    /// is not divided by w.
    pub fn transform(self, matrix: Matrix4x4) -> Self {
        self.transform_normal(matrix) + matrix.translation()
    }

    /// The direction transformed by `matrix`, which leaves its translation out.
    pub fn transform_normal(self, matrix: Matrix4x4) -> Self {
        Self::new(matrix.m11, matrix.m12, matrix.m13) * self.x
            + Self::new(matrix.m21, matrix.m22, matrix.m23) * self.y
            + Self::new(matrix.m31, matrix.m32, matrix.m33) * self.z
    }

    /// The vector turned by the unit quaternion `rotation`.
    pub fn transform_by_quaternion(self, rotation: Quaternion) -> Self {
        let axis = Self::new(rotation.x, rotation.y, rotation.z);
        let twice = axis.cross(self) * 2.0;
        self + twice * rotation.w + axis.cross(twice)
    }
}

impl Vector4 {
    /// The unit vector along x.
    pub const UNIT_X: Self = Self::new(1.0, 0.0, 0.0, 0.0);
    /// The unit vector along y.
    pub const UNIT_Y: Self = Self::new(0.0, 1.0, 0.0, 0.0);
    /// The unit vector along z.
    pub const UNIT_Z: Self = Self::new(0.0, 0.0, 1.0, 0.0);
    /// The unit vector along w.
    pub const UNIT_W: Self = Self::new(0.0, 0.0, 0.0, 1.0);

    /// The vector with `xyz` as its first three components.
    pub const fn from_xyz(xyz: Vector3, w: f32) -> Self {
        Self::new(xyz.x, xyz.y, xyz.z, w)
    }

    /// The first three components.
    pub const fn as_vector3(self) -> Vector3 {
        Vector3::new(self.x, self.y, self.z)
    }
}

/// The row vector multiplied by the matrix, as C# `Vector4.Transform`.
impl Mul<Matrix4x4> for Vector4 {
    type Output = Self;

    fn mul(self, matrix: Matrix4x4) -> Self {
        let [x, y, z, w] = matrix.rows();
        x * self.x + y * self.y + z * self.z + w * self.w
    }
}

#[cfg(test)]
#[path = "tests/vector.rs"]
mod tests;

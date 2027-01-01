//! The integer vectors of grid coordinates.

use core::fmt;
use core::ops::{Add, AddAssign, Mul, Neg, Sub, SubAssign};

use crate::tuple_serde::tuple_serde;
use crate::{Vector2, Vector3};

/// Implements what both integer vectors share, component by component.
macro_rules! vector_int {
    ($ty:ident, $float:ident, $to_float:ident, $count:literal, $($field:ident),+) => {
        impl $ty {
            /// Every component 0.
            pub const ZERO: Self = Self { $($field: 0),+ };
            /// Every component 1.
            pub const ONE: Self = Self { $($field: 1),+ };

            /// Creates a vector from its components.
            pub const fn new($($field: i32),+) -> Self {
                Self { $($field),+ }
            }

            /// The vector of `array`'s components, in order.
            pub const fn from_array(array: [i32; $count]) -> Self {
                let [$($field),+] = array;
                Self { $($field),+ }
            }

            /// The components, in order.
            pub const fn to_array(self) -> [i32; $count] {
                [$(self.$field),+]
            }

            /// The smaller of each pair of components.
            pub fn min(self, other: Self) -> Self {
                Self { $($field: self.$field.min(other.$field)),+ }
            }

            /// The larger of each pair of components.
            pub fn max(self, other: Self) -> Self {
                Self { $($field: self.$field.max(other.$field)),+ }
            }

            /// Each component of `value` rounded down to an integer.
            ///
            /// # Panics
            ///
            /// When a component is not finite.
            pub fn floor_to_int(value: $float) -> Self {
                assert!(value.is_finite(), "{value:?} is not finite");
                Self { $($field: libm::floorf(value.$field) as i32),+ }
            }

            /// The vector as floating-point components.
            pub const fn $to_float(self) -> $float {
                $float { $($field: self.$field as f32),+ }
            }
        }

        impl fmt::Display for $ty {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                let mut separator = concat!(stringify!($ty), "(");
                for component in self.to_array() {
                    f.write_str(separator)?;
                    fmt::Display::fmt(&component, f)?;
                    separator = ", ";
                }
                f.write_str(")")
            }
        }

        impl From<[i32; $count]> for $ty {
            fn from(array: [i32; $count]) -> Self {
                Self::from_array(array)
            }
        }

        impl From<$ty> for [i32; $count] {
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

        impl Mul<i32> for $ty {
            type Output = Self;

            fn mul(self, scale: i32) -> Self {
                Self { $($field: self.$field * scale),+ }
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

        tuple_serde!($ty, i32, $count);
    };
}

/// A 2D vector of integers, for grid coordinates, cells and pixel sizes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Vector2Int {
    /// The first component.
    pub x: i32,
    /// The second component.
    pub y: i32,
}

/// A 3D vector of integers, for grid coordinates and cells.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Vector3Int {
    /// The first component.
    pub x: i32,
    /// The second component.
    pub y: i32,
    /// The third component.
    pub z: i32,
}

vector_int!(Vector2Int, Vector2, to_vector2, 2, x, y);
vector_int!(Vector3Int, Vector3, to_vector3, 3, x, y, z);

impl Vector2Int {
    /// `(0, 1)`.
    pub const UP: Self = Self::new(0, 1);
    /// `(1, 0)`.
    pub const RIGHT: Self = Self::new(1, 0);
}

impl Vector3Int {
    /// `(0, 1, 0)`.
    pub const UP: Self = Self::new(0, 1, 0);
    /// `(1, 0, 0)`.
    pub const RIGHT: Self = Self::new(1, 0, 0);
    /// `(0, 0, 1)`, the node forward axis.
    pub const FORWARD: Self = Self::new(0, 0, 1);
}

#[cfg(test)]
#[path = "tests/vector_int.rs"]
mod tests;

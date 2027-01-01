//! The boolean vectors, one flag per axis.

use crate::tuple_serde::tuple_serde;

macro_rules! bool_vector {
    ($ty:ident, $count:literal, $($field:ident),+) => {
        impl $ty {
            /// Every component `false`.
            pub const FALSE: Self = Self { $($field: false),+ };
            /// Every component `true`.
            pub const TRUE: Self = Self { $($field: true),+ };

            /// Creates a boolean vector from its components.
            pub const fn new($($field: bool),+) -> Self {
                Self { $($field),+ }
            }

            /// The vector of `array`'s components, in order.
            pub const fn from_array(array: [bool; $count]) -> Self {
                let [$($field),+] = array;
                Self { $($field),+ }
            }

            /// The components, in order.
            pub const fn to_array(self) -> [bool; $count] {
                [$(self.$field),+]
            }

            /// Whether any component is `true`.
            pub const fn any(self) -> bool {
                $(self.$field)||+
            }

            /// Whether every component is `true`.
            pub const fn all(self) -> bool {
                $(self.$field)&&+
            }
        }

        tuple_serde!($ty, bool, $count);
    };
}

/// Two flags, one per axis.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct BVec2 {
    /// The flag of the x axis.
    pub x: bool,
    /// The flag of the y axis.
    pub y: bool,
}

/// Three flags, one per axis.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct BVec3 {
    /// The flag of the x axis.
    pub x: bool,
    /// The flag of the y axis.
    pub y: bool,
    /// The flag of the z axis.
    pub z: bool,
}

bool_vector!(BVec2, 2, x, y);
bool_vector!(BVec3, 3, x, y, z);

#[cfg(test)]
#[path = "tests/bool_vector.rs"]
mod tests;

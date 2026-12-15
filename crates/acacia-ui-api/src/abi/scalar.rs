//! Wire scalars. Each one fixes an explicit integer or float width and the
//! extra invariant the schema attaches to it.

use super::{AbiConstraint, AbiDecodeError, AbiType, abi_require_len};

macro_rules! impl_integer_scalar {
    ($ty:ty, $name:literal, $size:literal) => {
        impl AbiType for $ty {
            const ABI_NAME: &'static str = $name;
            const ABI_SIZE: u32 = $size;
            const ABI_ALIGN: u32 = $size;

            fn abi_write(&self, out: &mut [u8]) {
                out[..$size].copy_from_slice(&self.to_le_bytes());
            }

            fn abi_read(input: &[u8]) -> Result<Self, AbiDecodeError> {
                abi_require_len($name, input, $size)?;
                let mut bytes = [0u8; $size];
                bytes.copy_from_slice(&input[..$size]);
                Ok(<$ty>::from_le_bytes(bytes))
            }
        }
    };
}

macro_rules! impl_float_scalar {
    ($ty:ty, $name:literal, $size:literal) => {
        impl AbiType for $ty {
            const ABI_NAME: &'static str = $name;
            const ABI_SIZE: u32 = $size;
            const ABI_ALIGN: u32 = $size;
            const ABI_CONSTRAINT: Option<AbiConstraint> = Some(AbiConstraint::Finite);

            fn abi_write(&self, out: &mut [u8]) {
                out[..$size].copy_from_slice(&self.to_le_bytes());
            }

            fn abi_read(input: &[u8]) -> Result<Self, AbiDecodeError> {
                abi_require_len($name, input, $size)?;
                let mut bytes = [0u8; $size];
                bytes.copy_from_slice(&input[..$size]);
                let value = <$ty>::from_le_bytes(bytes);
                if !value.is_finite() {
                    return Err(AbiDecodeError::NonFinite {
                        record: $name,
                        field: "value",
                    });
                }
                Ok(value)
            }
        }
    };
}

impl_integer_scalar!(u8, "u8", 1);
impl_integer_scalar!(u16, "u16", 2);
impl_integer_scalar!(u32, "u32", 4);
impl_integer_scalar!(i32, "i32", 4);
impl_integer_scalar!(u64, "u64", 8);
impl_integer_scalar!(i64, "i64", 8);
impl_float_scalar!(f32, "f32", 4);
impl_float_scalar!(f64, "f64", 8);

macro_rules! impl_float32_array_scalar {
    ($len:literal, $name:literal) => {
        impl AbiType for [f32; $len] {
            const ABI_NAME: &'static str = $name;
            const ABI_SIZE: u32 = ($len * 4) as u32;
            const ABI_ALIGN: u32 = 4;
            const ABI_CONSTRAINT: Option<AbiConstraint> = Some(AbiConstraint::Finite);

            fn abi_write(&self, out: &mut [u8]) {
                for (index, value) in self.iter().enumerate() {
                    value.abi_write(&mut out[index * 4..index * 4 + 4]);
                }
            }

            fn abi_read(input: &[u8]) -> Result<Self, AbiDecodeError> {
                abi_require_len(Self::ABI_NAME, input, Self::ABI_SIZE)?;
                let mut value = [0.0f32; $len];
                for (index, slot) in value.iter_mut().enumerate() {
                    *slot = f32::abi_read(&input[index * 4..index * 4 + 4])?;
                }
                Ok(value)
            }
        }
    };
}

impl_float32_array_scalar!(2, "[f32; 2]");
impl_float32_array_scalar!(3, "[f32; 3]");
impl_float32_array_scalar!(4, "[f32; 4]");

impl AbiType for [u8; 16] {
    const ABI_NAME: &'static str = "[u8; 16]";
    const ABI_SIZE: u32 = 16;
    const ABI_ALIGN: u32 = 1;

    fn abi_write(&self, out: &mut [u8]) {
        out[..16].copy_from_slice(self);
    }

    fn abi_read(input: &[u8]) -> Result<Self, AbiDecodeError> {
        abi_require_len(Self::ABI_NAME, input, Self::ABI_SIZE)?;
        let mut value = [0u8; 16];
        value.copy_from_slice(&input[..16]);
        Ok(value)
    }
}

// ---------------------------------------------------------------------------
// Constrained scalars
// ---------------------------------------------------------------------------

/// A wire boolean: a `u32` that is exactly zero or one.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UIBool(u32);

impl UIBool {
    pub const FALSE: Self = Self(0);
    pub const TRUE: Self = Self(1);

    pub const fn new(value: bool) -> Self {
        Self(value as u32)
    }

    pub const fn get(self) -> bool {
        self.0 != 0
    }

    pub const fn raw(self) -> u32 {
        self.0
    }
}

impl From<bool> for UIBool {
    fn from(value: bool) -> Self {
        Self::new(value)
    }
}

impl From<UIBool> for bool {
    fn from(value: UIBool) -> Self {
        value.get()
    }
}

impl AbiType for UIBool {
    const ABI_NAME: &'static str = "u32";
    const ABI_SIZE: u32 = 4;
    const ABI_ALIGN: u32 = 4;
    const ABI_CONSTRAINT: Option<AbiConstraint> = Some(AbiConstraint::Boolean);

    fn abi_write(&self, out: &mut [u8]) {
        self.0.abi_write(out);
    }

    fn abi_read(input: &[u8]) -> Result<Self, AbiDecodeError> {
        let value = u32::abi_read(input)?;
        if value > 1 {
            return Err(AbiDecodeError::NotBoolean {
                record: "UIBool",
                field: "value",
                value,
            });
        }
        Ok(Self(value))
    }
}

/// A reserved `u32` that must always be zero.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UIReserved32(u32);

impl UIReserved32 {
    pub const ZERO: Self = Self(0);
}

impl AbiType for UIReserved32 {
    const ABI_NAME: &'static str = "u32";
    const ABI_SIZE: u32 = 4;
    const ABI_ALIGN: u32 = 4;
    const ABI_CONSTRAINT: Option<AbiConstraint> = Some(AbiConstraint::Reserved);

    fn abi_write(&self, out: &mut [u8]) {
        0u32.abi_write(out);
    }

    fn abi_read(input: &[u8]) -> Result<Self, AbiDecodeError> {
        let value = u32::abi_read(input)?;
        if value != 0 {
            return Err(AbiDecodeError::ReservedNotZero {
                record: "UIReserved32",
                field: "reserved",
            });
        }
        Ok(Self::ZERO)
    }
}

/// A finite, non-negative `f32`: sizes, extents, and durations on the wire.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd)]
pub struct UIExtent(f32);

impl UIExtent {
    pub const ZERO: Self = Self(0.0);

    pub fn new(value: f32) -> Option<Self> {
        (value.is_finite() && value >= 0.0).then_some(Self(value))
    }

    pub const fn get(self) -> f32 {
        self.0
    }
}

impl AbiType for UIExtent {
    const ABI_NAME: &'static str = "f32";
    const ABI_SIZE: u32 = 4;
    const ABI_ALIGN: u32 = 4;
    const ABI_CONSTRAINT: Option<AbiConstraint> = Some(AbiConstraint::NonNegative);

    fn abi_write(&self, out: &mut [u8]) {
        self.0.abi_write(out);
    }

    fn abi_read(input: &[u8]) -> Result<Self, AbiDecodeError> {
        let value = f32::abi_read(input)?;
        Self::new(value).ok_or(AbiDecodeError::OutOfRange {
            record: "UIExtent",
            field: "value",
        })
    }
}

/// A finite `f32` inside the closed interval `[0, 1]`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd)]
pub struct UIUnitScalar(f32);

impl UIUnitScalar {
    pub const ZERO: Self = Self(0.0);
    pub const ONE: Self = Self(1.0);

    pub fn new(value: f32) -> Option<Self> {
        (value.is_finite() && (0.0..=1.0).contains(&value)).then_some(Self(value))
    }

    pub const fn get(self) -> f32 {
        self.0
    }
}

impl AbiType for UIUnitScalar {
    const ABI_NAME: &'static str = "f32";
    const ABI_SIZE: u32 = 4;
    const ABI_ALIGN: u32 = 4;
    const ABI_CONSTRAINT: Option<AbiConstraint> = Some(AbiConstraint::UnitInterval);

    fn abi_write(&self, out: &mut [u8]) {
        self.0.abi_write(out);
    }

    fn abi_read(input: &[u8]) -> Result<Self, AbiDecodeError> {
        let value = f32::abi_read(input)?;
        Self::new(value).ok_or(AbiDecodeError::OutOfRange {
            record: "UIUnitScalar",
            field: "value",
        })
    }
}

/// A wire boolean stored in one byte: exactly zero or one.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UIBool8(u8);

impl UIBool8 {
    pub const FALSE: Self = Self(0);
    pub const TRUE: Self = Self(1);

    pub const fn new(value: bool) -> Self {
        Self(value as u8)
    }

    pub const fn get(self) -> bool {
        self.0 != 0
    }
}

impl From<bool> for UIBool8 {
    fn from(value: bool) -> Self {
        Self::new(value)
    }
}

impl From<UIBool8> for bool {
    fn from(value: UIBool8) -> Self {
        value.get()
    }
}

impl AbiType for UIBool8 {
    const ABI_NAME: &'static str = "u8";
    const ABI_SIZE: u32 = 1;
    const ABI_ALIGN: u32 = 1;
    const ABI_CONSTRAINT: Option<AbiConstraint> = Some(AbiConstraint::Boolean);

    fn abi_write(&self, out: &mut [u8]) {
        self.0.abi_write(out);
    }

    fn abi_read(input: &[u8]) -> Result<Self, AbiDecodeError> {
        let value = u8::abi_read(input)?;
        if value > 1 {
            return Err(AbiDecodeError::NotBoolean {
                record: "UIBool8",
                field: "value",
                value: u32::from(value),
            });
        }
        Ok(Self(value))
    }
}

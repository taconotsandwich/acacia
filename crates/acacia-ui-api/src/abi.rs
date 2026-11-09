//! Layout, validation, and codec spine shared by every ABI record in this
//! crate.
//!
//! Every cross-language record is a `#[repr(C)]` Rust struct whose field
//! offsets are read back from the compiler with `offset_of!`, so the emitted
//! ABI manifest and the Rust declaration can never describe different bytes.
//! Values cross the boundary as explicit little-endian fields; nothing is
//! reinterpreted from a Rust value, so no ABI record depends on Rust enum
//! layout, a native pointer, or a platform-sized integer.

mod compound;
mod macros;
mod scalar;

pub use scalar::{UiBool, UiBool8, UiExtent, UiReserved32, UiUnitScalar};

/// Version of the whole ABI schema. Every wire message carries it.
pub const UI_ABI_SCHEMA_VERSION: u32 = 1;

/// Widest record `abi_is_zeroed` can inspect, in bytes.
pub const ABI_ZERO_CHECK_LIMIT: usize = 128;

/// Widest value an `abi_option!` specialization may wrap, in bytes.
pub const ABI_OPTION_VALUE_LIMIT: usize = 64;

/// Widest `abi_option!` record, in bytes.
pub const ABI_OPTION_RECORD_LIMIT: usize = ABI_OPTION_VALUE_LIMIT + 8;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Every way a wire message can fail validation before its contents are
/// exposed to a caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AbiError {
    #[error("{record} needs {needed} bytes but only {available} are available")]
    Truncated {
        record: &'static str,
        needed: u32,
        available: u32,
    },

    #[error("{enumeration} has no variant with discriminant {value}")]
    UnknownDiscriminant {
        enumeration: &'static str,
        value: u32,
    },

    #[error("{record}.{field} is not a finite number")]
    NonFinite {
        record: &'static str,
        field: &'static str,
    },

    #[error("{record}.{field} must be 0 or 1 but is {value}")]
    NotBoolean {
        record: &'static str,
        field: &'static str,
        value: u32,
    },

    #[error("{record}.{field} is reserved and must be zero")]
    ReservedNotZero {
        record: &'static str,
        field: &'static str,
    },

    #[error("{record}.{field} is outside its permitted range")]
    OutOfRange {
        record: &'static str,
        field: &'static str,
    },

    #[error("{union_name} discriminant {kind} does not accept a {payload} payload")]
    PayloadKindMismatch {
        union_name: &'static str,
        kind: u32,
        payload: &'static str,
    },

    #[error("UI message header: unsupported version {actual}; expected {UI_ABI_SCHEMA_VERSION}")]
    UnsupportedVersion { actual: u32 },

    #[error("message header is malformed: {reason}")]
    MalformedHeader { reason: &'static str },

    #[error("{what} range [{offset}, {offset}+{len}) leaves the message arena")]
    ArenaOutOfBounds {
        what: &'static str,
        offset: u32,
        len: u32,
    },

    #[error("{what} at offset {offset} is not aligned to {align} bytes")]
    Misaligned {
        what: &'static str,
        offset: u32,
        align: u32,
    },

    #[error("{what} is not valid UTF-8")]
    InvalidUtf8 { what: &'static str },

    #[error("{what} count {count} exceeds the ABI limit of {limit}")]
    LimitExceeded {
        what: &'static str,
        count: u64,
        limit: u32,
    },
}

// ---------------------------------------------------------------------------
// Layout description
// ---------------------------------------------------------------------------

/// The extra invariant a field carries beyond its integer width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AbiConstraint {
    /// Exactly zero or one.
    Boolean,
    /// Exactly zero.
    Reserved,
    /// Finite IEEE-754 value.
    Finite,
    /// Finite value inside the closed interval `[0, 1]`.
    UnitInterval,
    /// Finite value greater than or equal to zero.
    NonNegative,
}

/// One field of an ABI record, in declaration order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AbiFieldDesc {
    pub name: &'static str,
    pub ty: &'static str,
    pub element: Option<&'static str>,
    pub constraint: Option<AbiConstraint>,
    pub offset: u32,
    pub size: u32,
    pub align: u32,
}

/// One variant of an ABI enum or tagged union.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AbiVariantDesc {
    pub name: &'static str,
    pub discriminant: u32,
    /// Payload record or scalar carried by this variant, if any.
    pub payload: Option<&'static str>,
    /// Element type of a payload that is a list reference.
    pub element: Option<&'static str>,
}

/// Shared layout facts every ABI type reports to the manifest.
pub trait AbiType: Copy + Sized {
    const ABI_NAME: &'static str;
    const ABI_SIZE: u32;
    const ABI_ALIGN: u32;
    /// Element type of a reference field, for `UiSliceRef<T>`.
    const ABI_ELEMENT: Option<&'static str> = None;
    /// Extra invariant enforced by `abi_read`.
    const ABI_CONSTRAINT: Option<AbiConstraint> = None;

    /// Write exactly `ABI_SIZE` bytes into `out`, zeroing padding.
    fn abi_write(&self, out: &mut [u8]);

    /// Read the value from at least `ABI_SIZE` bytes, rejecting anything the
    /// schema forbids.
    fn abi_read(input: &[u8]) -> Result<Self, AbiError>;
}

/// An ABI record: a fixed-size struct with ordered, concretely typed fields.
pub trait AbiRecord: AbiType {
    const ABI_FIELDS: &'static [AbiFieldDesc];
}

/// A fieldless ABI enum with explicit zero-based discriminants.
pub trait AbiEnum: AbiType {
    const ABI_REPR: &'static str;
    const ABI_VARIANTS: &'static [AbiVariantDesc];
}

/// A stable identifier: a transparent newtype over one explicit integer width.
pub trait AbiId: AbiType {
    const ABI_REPR: &'static str;
}

/// A bit mask over one explicit integer width, with named bits.
pub trait AbiMask: AbiType {
    const ABI_REPR: &'static str;
    const ABI_BITS: &'static [(&'static str, u32)];
}

/// A tagged union: an explicit discriminant plus one payload per variant.
pub trait AbiUnion: AbiType {
    const ABI_DISCRIMINANT: &'static str;
    const ABI_PAYLOAD_OFFSET: u32;
    const ABI_PAYLOAD_SIZE: u32;
    const ABI_VARIANTS: &'static [AbiVariantDesc];
}

// ---------------------------------------------------------------------------
// Const layout arithmetic
// ---------------------------------------------------------------------------

/// Round `value` up to the next multiple of `align`.
pub const fn abi_align_up(value: u32, align: u32) -> u32 {
    let remainder = value % align;
    if remainder == 0 {
        value
    } else {
        value + (align - remainder)
    }
}

/// Largest value in `values`, or zero when empty.
pub const fn abi_max(values: &[u32]) -> u32 {
    let mut best = 0;
    let mut index = 0;
    while index < values.len() {
        if values[index] > best {
            best = values[index];
        }
        index += 1;
    }
    best
}

/// Largest alignment in `values`, never below one.
pub const fn abi_max_align(values: &[u32]) -> u32 {
    let best = abi_max(values);
    if best == 0 { 1 } else { best }
}

// ---------------------------------------------------------------------------
// Union payload storage
// ---------------------------------------------------------------------------

/// Byte block standing in for a C union with 1-byte alignment.
#[repr(C, align(1))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AbiPayload1<const N: usize>(pub [u8; N]);

/// Byte block standing in for a C union with 4-byte alignment.
#[repr(C, align(4))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AbiPayload4<const N: usize>(pub [u8; N]);

/// Byte block standing in for a C union with 8-byte alignment.
#[repr(C, align(8))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AbiPayload8<const N: usize>(pub [u8; N]);

/// Uniform access to the byte block behind a union payload.
pub trait AbiPayloadBytes: Copy {
    const PAYLOAD_LEN: usize;
    fn zeroed() -> Self;
    fn bytes(&self) -> &[u8];
    fn bytes_mut(&mut self) -> &mut [u8];
}

macro_rules! impl_payload_bytes {
    ($name:ident) => {
        impl<const N: usize> AbiPayloadBytes for $name<N> {
            const PAYLOAD_LEN: usize = N;

            fn zeroed() -> Self {
                Self([0u8; N])
            }

            fn bytes(&self) -> &[u8] {
                &self.0
            }

            fn bytes_mut(&mut self) -> &mut [u8] {
                &mut self.0
            }
        }
    };
}

impl_payload_bytes!(AbiPayload1);
impl_payload_bytes!(AbiPayload4);
impl_payload_bytes!(AbiPayload8);

// ---------------------------------------------------------------------------
// Shared read helpers used by generated code
// ---------------------------------------------------------------------------

/// Whether a value encodes to nothing but zero bytes. Records wider than
/// [`ABI_ZERO_CHECK_LIMIT`] are never treated as zeroed.
pub fn abi_is_zeroed<T: AbiType>(value: &T) -> bool {
    let size = T::ABI_SIZE as usize;
    if size > ABI_ZERO_CHECK_LIMIT {
        return false;
    }
    let mut buffer = [0u8; ABI_ZERO_CHECK_LIMIT];
    value.abi_write(&mut buffer[..size]);
    buffer[..size].iter().all(|byte| *byte == 0)
}

/// Reject an input buffer shorter than one record.
pub fn abi_require_len(record: &'static str, input: &[u8], needed: u32) -> Result<(), AbiError> {
    if input.len() < needed as usize {
        return Err(AbiError::Truncated {
            record,
            needed,
            available: input.len().min(u32::MAX as usize) as u32,
        });
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/abi/mod.rs"]
mod tests;

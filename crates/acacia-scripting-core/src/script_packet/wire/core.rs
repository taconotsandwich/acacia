use std::fmt;
use std::str;

pub(super) use super::super::limits::{
    LimitError, LimitKind, MAX_PACKET_BYTES, ensure_limit, ensure_packet_bytes, ensure_text_bytes,
};

pub const PACKET_MAGIC: u32 = 0x5053_4341;
pub const PACKET_ABI_V1: u16 = 1;
pub const PACKET_HEADER_BYTES: usize = 64;
pub const PACKET_ALIGNMENT: usize = 8;

pub const PACKET_FLAG_RESPONSE: u16 = 0x0001;
pub const PACKET_FLAG_RESET_CACHES: u16 = 0x0002;
pub const PACKET_FLAG_UNCHANGED: u16 = 0x0004;
pub const PACKET_FLAG_FATAL: u16 = 0x0008;
pub const PACKET_KNOWN_FLAGS: u16 =
    PACKET_FLAG_RESPONSE | PACKET_FLAG_RESET_CACHES | PACKET_FLAG_UNCHANGED | PACKET_FLAG_FATAL;

pub const FETCH_FLAG_FIXED_BLOB: u16 = 0x0001;
pub const FETCH_FLAG_ALL_DYNAMIC_FIELDS: u16 = 0x0002;
pub const FETCH_FLAG_RESOLVE_REFERENCES: u16 = 0x0004;
pub const FETCH_FLAG_METADATA_ONLY: u16 = 0x0008;
pub const FETCH_KNOWN_FLAGS: u16 = FETCH_FLAG_FIXED_BLOB
    | FETCH_FLAG_ALL_DYNAMIC_FIELDS
    | FETCH_FLAG_RESOLVE_REFERENCES
    | FETCH_FLAG_METADATA_ONLY;

pub const PATCH_FLAG_DETACHED_REFERENCE_IDS: u32 = 0x0000_0001;
pub const PATCH_KNOWN_FLAGS: u32 = PATCH_FLAG_DETACHED_REFERENCE_IDS;

pub const DYNAMIC_FIELD_FLAG_IS_NULL: u16 = 0x0001;
pub const DYNAMIC_FIELD_FLAG_CONTAINS_REFERENCES: u16 = 0x0002;
pub const DYNAMIC_FIELD_KNOWN_FLAGS: u16 =
    DYNAMIC_FIELD_FLAG_IS_NULL | DYNAMIC_FIELD_FLAG_CONTAINS_REFERENCES;

pub const RESOLVED_REFERENCE_FLAG_NULL: u16 = 0x0001;
pub const RESOLVED_REFERENCE_FLAG_HANDLE_PRESENT: u16 = 0x0002;
pub const RESOLVED_REFERENCE_FLAG_NAME_PRESENT: u16 = 0x0004;
pub const RESOLVED_REFERENCE_KNOWN_FLAGS: u16 = RESOLVED_REFERENCE_FLAG_NULL
    | RESOLVED_REFERENCE_FLAG_HANDLE_PRESENT
    | RESOLVED_REFERENCE_FLAG_NAME_PRESENT;

pub const INSTALL_HANDLE_RESULT_FLAG_INSTALLED_CANDIDATE: u32 = 0x0000_0001;
pub const INSTALL_HANDLE_RESULT_FLAG_EXISTING_WINNER: u32 = 0x0000_0002;
pub const INSTALL_HANDLE_RESULT_KNOWN_FLAGS: u32 =
    INSTALL_HANDLE_RESULT_FLAG_INSTALLED_CANDIDATE | INSTALL_HANDLE_RESULT_FLAG_EXISTING_WINNER;

pub const PREPARE_RECEIPT_FLAG_CREATED_TABLE: u32 = 0x0000_0001;
pub const PREPARE_RECEIPT_FLAG_NO_TABLE: u32 = 0x0000_0002;
pub const PREPARE_RECEIPT_FLAG_HAS_RETIREMENTS: u32 = 0x0000_0004;
pub const PREPARE_RECEIPT_KNOWN_FLAGS: u32 = PREPARE_RECEIPT_FLAG_CREATED_TABLE
    | PREPARE_RECEIPT_FLAG_NO_TABLE
    | PREPARE_RECEIPT_FLAG_HAS_RETIREMENTS;

pub const PHASE_ENTRY_FLAG_START: u32 = 0x0000_0001;
pub const PHASE_ENTRY_FLAG_INVOKE: u32 = 0x0000_0002;
pub const PHASE_ENTRY_KNOWN_FLAGS: u32 = PHASE_ENTRY_FLAG_START | PHASE_ENTRY_FLAG_INVOKE;

macro_rules! wire_enum {
    (
        $(#[$attribute:meta])*
        pub enum $name:ident: $repr:ty {
            $($variant:ident = $value:expr_2021),+ $(,)?
        }
        field = $field:literal
    ) => {
        $(#[$attribute])*
        #[repr($repr)]
        pub enum $name {
            $($variant = $value),+
        }

        impl TryFrom<$repr> for $name {
            type Error = WireError;

            fn try_from(value: $repr) -> Result<Self, Self::Error> {
                match value {
                    $($value => Ok(Self::$variant),)+
                    _ => Err(WireError::InvalidEnum {
                        field: $field,
                        value: value as u64,
                    }),
                }
            }
        }

        impl From<$name> for $repr {
            fn from(value: $name) -> Self {
                value as $repr
            }
        }
    };
}

wire_enum! {
    #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
    pub enum Opcode: u16 {
        Fetch = 0x0001,
        PatchNonReference = 0x0002,
        InstallHandles = 0x0003,
        Prepare = 0x0010,
        FetchPrepared = 0x0011,
        Commit = 0x0012,
        Abort = 0x0013,
        DispatchPhase = 0x8001,
        DispatchControl = 0x8002
    }
    field = "opcode"
}

wire_enum! {
    #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
    pub enum DynamicEncoding: u16 {
        Opaque = 0,
        Scalar = 1,
        Array = 2,
        List = 3,
        Dictionary = 4,
        Set = 5
    }
    field = "dynamic field encoding"
}

wire_enum! {
    #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
    pub enum ReferenceRole: u16 {
        Fixed = 0,
        DynamicElement = 1,
        DynamicValue = 2
    }
    field = "reference role"
}

wire_enum! {
    #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
    pub enum PacketStatus: u32 {
        Ok = 0,
        InvalidPacket = 1,
        AbiMismatch = 2,
        BufferTooSmall = 3,
        LimitExceeded = 4,
        NotFound = 5,
        IdentityMismatch = 6,
        RevisionConflict = 7,
        TransactionNotFound = 8,
        TransactionState = 9,
        HandleRejected = 10,
        AccessViolation = 11,
        Internal = 12,
        FatalManaged = 13
    }
    field = "packet status"
}

wire_enum! {
    #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
    pub enum OwnerKind: u32 {
        Script = 0,
        Reference = 1
    }
    field = "owner kind"
}

wire_enum! {
    #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
    pub enum ScriptDispatchPhase: u16 {
        Update = 0,
        FixedUpdate = 1,
        LateUpdate = 2
    }
    field = "dispatch phase"
}

wire_enum! {
    #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
    pub enum ScriptDispatchControl: u16 {
        BeginFrame = 0,
        EndFrame = 1,
        Awake = 2,
        Enable = 3,
        Disable = 4,
        Destroy = 5,
        RetireReferences = 6,
        PumpEvents = 7,
        Collision3D = 8,
        Trigger3D = 9,
        Collision2D = 10,
        Trigger2D = 11,
        EntityDestroyed = 12,
        BindAttachment = 13,
        ApplicationQuit = 14,
        ApplicationFocusGained = 15,
        ApplicationFocusLost = 16,
        InvokeMethod = 17,
        InputFixedStep = 18,
        InputProviders = 19
    }
    field = "dispatch control"
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WireError {
    Truncated {
        offset: usize,
        required: usize,
        actual: usize,
    },
    BufferTooSmall {
        required: usize,
        capacity: usize,
    },
    InvalidMagic(u32),
    AbiVersion(u16),
    HeaderBytes(u16),
    InvalidEnum {
        field: &'static str,
        value: u64,
    },
    UnknownFlags {
        field: &'static str,
        flags: u64,
        known: u64,
    },
    InvalidUsedBytes {
        used: usize,
        packet_len: usize,
    },
    InvalidOffsetPair {
        field: &'static str,
        offset: u32,
        length_or_count: u32,
    },
    MisalignedOffset {
        field: &'static str,
        offset: u32,
    },
    RangeOverflow {
        field: &'static str,
    },
    RangeOutOfBounds {
        field: &'static str,
        offset: u32,
        length: u32,
        used: u32,
    },
    OverlappingRange {
        previous_end: u32,
        next_offset: u32,
    },
    NonCanonicalOffset {
        expected: u32,
        actual: u32,
    },
    TrailingBytes {
        expected_end: u32,
        used: u32,
    },
    NonZeroPadding {
        offset: u32,
    },
    NonZeroReserved {
        field: &'static str,
    },
    ZeroValue {
        field: &'static str,
    },
    InvalidOwnerKey(&'static str),
    InvalidSemantics(&'static str),
    InvalidUtf8,
    Limit(LimitError),
}

impl fmt::Display for WireError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated {
                offset,
                required,
                actual,
            } => write!(
                formatter,
                "packet is truncated at byte {offset}: need {required} bytes, have {actual}"
            ),
            Self::BufferTooSmall { required, capacity } => write!(
                formatter,
                "packet buffer is too small: need {required} bytes, capacity is {capacity}"
            ),
            Self::InvalidMagic(actual) => {
                write!(formatter, "invalid packet magic 0x{actual:08x}")
            }
            Self::AbiVersion(actual) => {
                write!(formatter, "unsupported packet ABI {actual}; expected v1")
            }
            Self::HeaderBytes(actual) => write!(formatter, "invalid header size {actual}"),
            Self::InvalidEnum { field, value } => {
                write!(formatter, "invalid {field} value {value}")
            }
            Self::UnknownFlags {
                field,
                flags,
                known,
            } => write!(
                formatter,
                "unknown {field} flags 0x{flags:x}; known mask is 0x{known:x}"
            ),
            Self::InvalidUsedBytes { used, packet_len } => write!(
                formatter,
                "invalid used byte count {used} for packet length {packet_len}"
            ),
            Self::InvalidOffsetPair {
                field,
                offset,
                length_or_count,
            } => write!(
                formatter,
                "{field} offset/count pair is not canonical: {offset}/{length_or_count}"
            ),
            Self::MisalignedOffset { field, offset } => {
                write!(formatter, "{field} offset {offset} is not 8-byte aligned")
            }
            Self::RangeOverflow { field } => write!(formatter, "{field} range overflows"),
            Self::RangeOutOfBounds {
                field,
                offset,
                length,
                used,
            } => write!(
                formatter,
                "{field} range {offset}..{} exceeds used bytes {used}",
                u64::from(*offset) + u64::from(*length)
            ),
            Self::OverlappingRange {
                previous_end,
                next_offset,
            } => write!(
                formatter,
                "packet ranges overlap: previous end {previous_end}, next offset {next_offset}"
            ),
            Self::NonCanonicalOffset { expected, actual } => write!(
                formatter,
                "non-canonical packet offset {actual}; expected {expected}"
            ),
            Self::TrailingBytes { expected_end, used } => write!(
                formatter,
                "packet has unreferenced trailing bytes: ranges end at {expected_end}, used is {used}"
            ),
            Self::NonZeroPadding { offset } => {
                write!(
                    formatter,
                    "packet alignment padding at byte {offset} is nonzero"
                )
            }
            Self::NonZeroReserved { field } => {
                write!(formatter, "reserved field {field} must be zero")
            }
            Self::ZeroValue { field } => write!(formatter, "{field} must be nonzero"),
            Self::InvalidOwnerKey(reason) => write!(formatter, "invalid owner key: {reason}"),
            Self::InvalidSemantics(reason) => {
                write!(formatter, "invalid packet semantics: {reason}")
            }
            Self::InvalidUtf8 => formatter.write_str("packet text is not valid UTF-8"),
            Self::Limit(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for WireError {}

impl From<LimitError> for WireError {
    fn from(value: LimitError) -> Self {
        Self::Limit(value)
    }
}

pub type WireResult<T> = Result<T, WireError>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PacketDirection {
    Request,
    Response,
}

pub(super) fn exact<const N: usize>(bytes: &[u8], offset: usize) -> WireResult<[u8; N]> {
    let end = offset
        .checked_add(N)
        .ok_or(WireError::RangeOverflow { field: "primitive" })?;
    let slice = bytes.get(offset..end).ok_or(WireError::Truncated {
        offset,
        required: end,
        actual: bytes.len(),
    })?;
    let mut result = [0; N];
    result.copy_from_slice(slice);
    Ok(result)
}

pub(super) fn exact_mut(bytes: &mut [u8], offset: usize, len: usize) -> WireResult<&mut [u8]> {
    let end = offset
        .checked_add(len)
        .ok_or(WireError::RangeOverflow { field: "primitive" })?;
    let actual = bytes.len();
    bytes.get_mut(offset..end).ok_or(WireError::Truncated {
        offset,
        required: end,
        actual,
    })
}

pub fn read_u16(bytes: &[u8], offset: usize) -> WireResult<u16> {
    Ok(u16::from_le_bytes(exact(bytes, offset)?))
}

pub fn read_u32(bytes: &[u8], offset: usize) -> WireResult<u32> {
    Ok(u32::from_le_bytes(exact(bytes, offset)?))
}

pub fn read_u64(bytes: &[u8], offset: usize) -> WireResult<u64> {
    Ok(u64::from_le_bytes(exact(bytes, offset)?))
}

pub fn write_u16(bytes: &mut [u8], offset: usize, value: u16) -> WireResult<()> {
    exact_mut(bytes, offset, 2)?.copy_from_slice(&value.to_le_bytes());
    Ok(())
}

pub fn write_u32(bytes: &mut [u8], offset: usize, value: u32) -> WireResult<()> {
    exact_mut(bytes, offset, 4)?.copy_from_slice(&value.to_le_bytes());
    Ok(())
}

pub fn write_u64(bytes: &mut [u8], offset: usize, value: u64) -> WireResult<()> {
    exact_mut(bytes, offset, 8)?.copy_from_slice(&value.to_le_bytes());
    Ok(())
}

pub(super) fn record_input(bytes: &[u8], size: usize) -> WireResult<&[u8]> {
    bytes.get(..size).ok_or(WireError::Truncated {
        offset: 0,
        required: size,
        actual: bytes.len(),
    })
}

pub(super) fn record_output(bytes: &mut [u8], size: usize) -> WireResult<&mut [u8]> {
    let actual = bytes.len();
    let output = bytes.get_mut(..size).ok_or(WireError::Truncated {
        offset: 0,
        required: size,
        actual,
    })?;
    output.fill(0);
    Ok(output)
}

pub(super) fn validate_zero(
    bytes: &[u8],
    offset: usize,
    length: usize,
    field: &'static str,
) -> WireResult<()> {
    let end = offset
        .checked_add(length)
        .ok_or(WireError::RangeOverflow { field })?;
    let reserved = bytes.get(offset..end).ok_or(WireError::Truncated {
        offset,
        required: end,
        actual: bytes.len(),
    })?;
    if reserved.iter().any(|byte| *byte != 0) {
        return Err(WireError::NonZeroReserved { field });
    }
    Ok(())
}

pub(super) fn validate_nonzero(value: u64, field: &'static str) -> WireResult<()> {
    if value == 0 {
        return Err(WireError::ZeroValue { field });
    }
    Ok(())
}

pub(super) fn validate_finite(value: f32, field: &'static str) -> WireResult<()> {
    if !value.is_finite() {
        return Err(WireError::InvalidSemantics(field));
    }
    Ok(())
}

pub(super) fn validate_known_flags(flags: u64, known: u64, field: &'static str) -> WireResult<()> {
    if flags & !known != 0 {
        return Err(WireError::UnknownFlags {
            field,
            flags,
            known,
        });
    }
    Ok(())
}

pub(super) fn validate_offset_pair(
    offset: u32,
    length_or_count: u32,
    field: &'static str,
) -> WireResult<()> {
    if (offset == 0) != (length_or_count == 0) {
        return Err(WireError::InvalidOffsetPair {
            field,
            offset,
            length_or_count,
        });
    }
    if offset != 0 && !(offset as usize).is_multiple_of(PACKET_ALIGNMENT) {
        return Err(WireError::MisalignedOffset { field, offset });
    }
    Ok(())
}

pub(super) fn aligned(value: usize) -> WireResult<usize> {
    value
        .checked_add(PACKET_ALIGNMENT - 1)
        .map(|value| value & !(PACKET_ALIGNMENT - 1))
        .ok_or(WireError::RangeOverflow { field: "alignment" })
}

pub trait WireRecord: Sized {
    const SIZE: usize;

    fn decode(bytes: &[u8]) -> WireResult<Self>;
    fn encode(&self, bytes: &mut [u8]) -> WireResult<()>;
}

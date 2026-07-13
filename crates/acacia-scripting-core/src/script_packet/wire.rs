use std::fmt;
use std::str;

use super::limits::{
    ensure_limit, ensure_packet_bytes, ensure_text_bytes, LimitError, LimitKind, MAX_PACKET_BYTES,
};

pub const PACKET_MAGIC: u32 = 0x5053_4341;
pub const PACKET_ABI_VERSION: u16 = 2;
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
            $($variant:ident = $value:expr),+ $(,)?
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
        BindAttachment = 13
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
            Self::AbiVersion(actual) => write!(formatter, "unsupported packet ABI {actual}"),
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
                write!(formatter, "packet alignment padding at byte {offset} is nonzero")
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

fn exact<const N: usize>(bytes: &[u8], offset: usize) -> WireResult<[u8; N]> {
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

fn exact_mut(bytes: &mut [u8], offset: usize, len: usize) -> WireResult<&mut [u8]> {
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

fn record_input(bytes: &[u8], size: usize) -> WireResult<&[u8]> {
    bytes.get(..size).ok_or(WireError::Truncated {
        offset: 0,
        required: size,
        actual: bytes.len(),
    })
}

fn record_output(bytes: &mut [u8], size: usize) -> WireResult<&mut [u8]> {
    let actual = bytes.len();
    let output = bytes.get_mut(..size).ok_or(WireError::Truncated {
        offset: 0,
        required: size,
        actual,
    })?;
    output.fill(0);
    Ok(output)
}

fn validate_zero(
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

fn validate_nonzero(value: u64, field: &'static str) -> WireResult<()> {
    if value == 0 {
        return Err(WireError::ZeroValue { field });
    }
    Ok(())
}

fn validate_finite(value: f32, field: &'static str) -> WireResult<()> {
    if !value.is_finite() {
        return Err(WireError::InvalidSemantics(field));
    }
    Ok(())
}

fn validate_known_flags(flags: u64, known: u64, field: &'static str) -> WireResult<()> {
    if flags & !known != 0 {
        return Err(WireError::UnknownFlags {
            field,
            flags,
            known,
        });
    }
    Ok(())
}

fn validate_offset_pair(offset: u32, length_or_count: u32, field: &'static str) -> WireResult<()> {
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

fn aligned(value: usize) -> WireResult<usize> {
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

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Digest128 {
    pub low: u64,
    pub high: u64,
}

impl Digest128 {
    pub const ZERO: Self = Self { low: 0, high: 0 };

    pub const fn is_zero(self) -> bool {
        self.low == 0 && self.high == 0
    }
}

impl WireRecord for Digest128 {
    const SIZE: usize = 16;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        Ok(Self {
            low: read_u64(bytes, 0)?,
            high: read_u64(bytes, 8)?,
        })
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u64(bytes, 0, self.low)?;
        write_u64(bytes, 8, self.high)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PacketHeader {
    pub opcode: Opcode,
    pub flags: u16,
    pub status: PacketStatus,
    pub used_bytes: u32,
    pub required_bytes: u32,
    pub record_count: u32,
    pub records_offset: u32,
    pub payload_offset: u32,
    pub payload_length: u32,
    pub request_id: u64,
    pub transaction_id: u64,
    pub storage_epoch: u64,
}

impl PacketHeader {
    pub fn request(opcode: Opcode, request_id: u64) -> Self {
        Self {
            opcode,
            flags: 0,
            status: PacketStatus::Ok,
            used_bytes: PACKET_HEADER_BYTES as u32,
            required_bytes: 0,
            record_count: 0,
            records_offset: 0,
            payload_offset: 0,
            payload_length: 0,
            request_id,
            transaction_id: 0,
            storage_epoch: 0,
        }
    }

    pub fn decode(packet: &[u8]) -> WireResult<Self> {
        ensure_packet_bytes(packet.len())?;
        let header = record_input(packet, PACKET_HEADER_BYTES)?;

        let magic = read_u32(header, 0)?;
        if magic != PACKET_MAGIC {
            return Err(WireError::InvalidMagic(magic));
        }
        let version = read_u16(header, 4)?;
        if version != PACKET_ABI_VERSION {
            return Err(WireError::AbiVersion(version));
        }
        let header_bytes = read_u16(header, 6)?;
        if usize::from(header_bytes) != PACKET_HEADER_BYTES {
            return Err(WireError::HeaderBytes(header_bytes));
        }

        let decoded = Self {
            opcode: Opcode::try_from(read_u16(header, 8)?)?,
            flags: read_u16(header, 10)?,
            status: PacketStatus::try_from(read_u32(header, 12)?)?,
            used_bytes: read_u32(header, 16)?,
            required_bytes: read_u32(header, 20)?,
            record_count: read_u32(header, 24)?,
            records_offset: read_u32(header, 28)?,
            payload_offset: read_u32(header, 32)?,
            payload_length: read_u32(header, 36)?,
            request_id: read_u64(header, 40)?,
            transaction_id: read_u64(header, 48)?,
            storage_epoch: read_u64(header, 56)?,
        };
        decoded.validate(packet.len())?;
        Ok(decoded)
    }

    pub fn encode(&self, packet: &mut [u8]) -> WireResult<()> {
        let header = record_output(packet, PACKET_HEADER_BYTES)?;
        validate_known_flags(
            u64::from(self.flags),
            u64::from(PACKET_KNOWN_FLAGS),
            "packet",
        )?;
        validate_offset_pair(self.records_offset, self.record_count, "top-level records")?;
        validate_offset_pair(self.payload_offset, self.payload_length, "byte payload")?;

        write_u32(header, 0, PACKET_MAGIC)?;
        write_u16(header, 4, PACKET_ABI_VERSION)?;
        write_u16(header, 6, PACKET_HEADER_BYTES as u16)?;
        write_u16(header, 8, self.opcode.into())?;
        write_u16(header, 10, self.flags)?;
        write_u32(header, 12, self.status.into())?;
        write_u32(header, 16, self.used_bytes)?;
        write_u32(header, 20, self.required_bytes)?;
        write_u32(header, 24, self.record_count)?;
        write_u32(header, 28, self.records_offset)?;
        write_u32(header, 32, self.payload_offset)?;
        write_u32(header, 36, self.payload_length)?;
        write_u64(header, 40, self.request_id)?;
        write_u64(header, 48, self.transaction_id)?;
        write_u64(header, 56, self.storage_epoch)?;
        Ok(())
    }

    fn validate(&self, packet_len: usize) -> WireResult<()> {
        validate_known_flags(
            u64::from(self.flags),
            u64::from(PACKET_KNOWN_FLAGS),
            "packet",
        )?;
        let used = self.used_bytes as usize;
        validate_nonzero(self.request_id, "PacketHeader.request_id")?;
        if !(PACKET_HEADER_BYTES..=packet_len).contains(&used) || used > MAX_PACKET_BYTES {
            return Err(WireError::InvalidUsedBytes { used, packet_len });
        }
        if self.required_bytes as usize > MAX_PACKET_BYTES {
            ensure_packet_bytes(self.required_bytes as usize)?;
        }
        validate_offset_pair(self.records_offset, self.record_count, "top-level records")?;
        validate_offset_pair(self.payload_offset, self.payload_length, "byte payload")?;
        if self.record_count != 0 && self.records_offset >= self.used_bytes {
            return Err(WireError::RangeOutOfBounds {
                field: "top-level records",
                offset: self.records_offset,
                length: 1,
                used: self.used_bytes,
            });
        }
        validate_range(
            self.payload_offset,
            self.payload_length,
            self.used_bytes,
            "byte payload",
        )?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WireRange {
    offset: u32,
    length: u32,
    field: &'static str,
}

impl WireRange {
    pub fn bytes(offset: u32, length: u32, field: &'static str) -> WireResult<Self> {
        validate_offset_pair(offset, length, field)?;
        Ok(Self {
            offset,
            length,
            field,
        })
    }

    pub fn records<R: WireRecord>(
        offset: u32,
        count: u32,
        field: &'static str,
    ) -> WireResult<Self> {
        validate_offset_pair(offset, count, field)?;
        let length = usize::try_from(count)
            .ok()
            .and_then(|count| count.checked_mul(R::SIZE))
            .and_then(|length| u32::try_from(length).ok())
            .ok_or(WireError::RangeOverflow { field })?;
        Ok(Self {
            offset,
            length,
            field,
        })
    }

    pub const fn offset(self) -> u32 {
        self.offset
    }

    pub const fn length(self) -> u32 {
        self.length
    }
}

fn validate_range(offset: u32, length: u32, used: u32, field: &'static str) -> WireResult<()> {
    validate_offset_pair(offset, length, field)?;
    if length == 0 {
        return Ok(());
    }
    let end = offset
        .checked_add(length)
        .ok_or(WireError::RangeOverflow { field })?;
    if offset < PACKET_HEADER_BYTES as u32 || end > used {
        return Err(WireError::RangeOutOfBounds {
            field,
            offset,
            length,
            used,
        });
    }
    Ok(())
}

#[derive(Clone, Copy, Debug)]
pub struct PacketView<'a> {
    packet: &'a [u8],
    header: PacketHeader,
}

impl<'a> PacketView<'a> {
    pub fn decode(packet: &'a [u8]) -> WireResult<Self> {
        let header = PacketHeader::decode(packet)?;
        Ok(Self { packet, header })
    }

    pub fn decode_request(packet: &'a [u8]) -> WireResult<Self> {
        let view = Self::decode(packet)?;
        view.validate_direction(PacketDirection::Request)?;
        Ok(view)
    }

    pub fn decode_request_with_records<R: WireRecord>(packet: &'a [u8]) -> WireResult<Self> {
        let view = Self::decode_request(packet)?;
        view.validate_top_level::<R>()?;
        Ok(view)
    }

    pub fn decode_response(packet: &'a [u8]) -> WireResult<Self> {
        let view = Self::decode(packet)?;
        view.validate_direction(PacketDirection::Response)?;
        Ok(view)
    }

    pub const fn header(&self) -> PacketHeader {
        self.header
    }

    pub fn bytes(&self) -> &'a [u8] {
        &self.packet[..self.header.used_bytes as usize]
    }

    pub fn range(&self, range: WireRange) -> WireResult<&'a [u8]> {
        validate_range(
            range.offset,
            range.length,
            self.header.used_bytes,
            range.field,
        )?;
        if range.length == 0 {
            return Ok(&[]);
        }
        let start = range.offset as usize;
        let end = start + range.length as usize;
        Ok(&self.packet[start..end])
    }

    pub fn byte_range(
        &self,
        offset: u32,
        length: u32,
        field: &'static str,
    ) -> WireResult<&'a [u8]> {
        self.range(WireRange::bytes(offset, length, field)?)
    }

    pub fn utf8(&self, offset: u32, length: u32, field: &'static str) -> WireResult<&'a str> {
        ensure_text_bytes(length as usize)?;
        str::from_utf8(self.byte_range(offset, length, field)?).map_err(|_| WireError::InvalidUtf8)
    }

    pub fn records<R: WireRecord>(
        &self,
        offset: u32,
        count: u32,
        field: &'static str,
    ) -> WireResult<Vec<R>> {
        let range = WireRange::records::<R>(offset, count, field)?;
        let bytes = self.range(range)?;
        bytes.chunks_exact(R::SIZE).map(R::decode).collect()
    }

    pub fn validate_canonical_ranges(&self, ranges: &[WireRange]) -> WireResult<()> {
        self.validate_canonical_region(PACKET_HEADER_BYTES as u32, self.header.used_bytes, ranges)
    }

    pub fn validate_canonical_subranges(
        &self,
        container: WireRange,
        ranges: &[WireRange],
    ) -> WireResult<()> {
        self.range(container)?;
        self.validate_canonical_region(
            container.offset,
            container.offset + container.length,
            ranges,
        )
    }

    fn validate_canonical_region(
        &self,
        region_start: u32,
        region_end: u32,
        ranges: &[WireRange],
    ) -> WireResult<()> {
        let mut ranges = ranges
            .iter()
            .copied()
            .filter(|range| range.length != 0)
            .collect::<Vec<_>>();
        ranges.sort_unstable_by_key(|range| range.offset);

        let mut previous_end = region_start;
        for range in ranges {
            validate_range(
                range.offset,
                range.length,
                self.header.used_bytes,
                range.field,
            )?;
            if range.offset < previous_end {
                return Err(WireError::OverlappingRange {
                    previous_end,
                    next_offset: range.offset,
                });
            }
            if range.offset + range.length > region_end {
                return Err(WireError::RangeOutOfBounds {
                    field: range.field,
                    offset: range.offset,
                    length: range.length,
                    used: region_end,
                });
            }
            let expected = u32::try_from(aligned(previous_end as usize)?)
                .map_err(|_| WireError::RangeOverflow { field: range.field })?;
            if range.offset != expected {
                return Err(WireError::NonCanonicalOffset {
                    expected,
                    actual: range.offset,
                });
            }
            for (index, byte) in self.packet[previous_end as usize..range.offset as usize]
                .iter()
                .enumerate()
            {
                if *byte != 0 {
                    return Err(WireError::NonZeroPadding {
                        offset: previous_end + index as u32,
                    });
                }
            }
            previous_end = range.offset + range.length;
        }

        if previous_end != region_end {
            return Err(WireError::TrailingBytes {
                expected_end: previous_end,
                used: region_end,
            });
        }
        Ok(())
    }

    pub fn validate_top_level<R: WireRecord>(&self) -> WireResult<()> {
        let records = WireRange::records::<R>(
            self.header.records_offset,
            self.header.record_count,
            "top-level records",
        )?;
        let payload = WireRange::bytes(
            self.header.payload_offset,
            self.header.payload_length,
            "byte payload",
        )?;
        self.validate_canonical_ranges(&[records, payload])
    }

    pub fn validate_empty_body(&self) -> WireResult<()> {
        if self.header.used_bytes != PACKET_HEADER_BYTES as u32
            || self.header.record_count != 0
            || self.header.records_offset != 0
            || self.header.payload_offset != 0
            || self.header.payload_length != 0
        {
            return Err(WireError::InvalidSemantics(
                "opcode requires an empty packet body",
            ));
        }
        Ok(())
    }

    pub fn validate_direction(&self, direction: PacketDirection) -> WireResult<()> {
        let header = self.header;
        match direction {
            PacketDirection::Request => {
                if header.flags != 0 {
                    return Err(WireError::InvalidSemantics(
                        "request flags must all be zero",
                    ));
                }
                if header.status != PacketStatus::Ok {
                    return Err(WireError::InvalidSemantics("request status must be OK"));
                }
                if header.required_bytes != 0 {
                    return Err(WireError::InvalidSemantics(
                        "request required_bytes must be zero",
                    ));
                }
                let reverse_dispatch = matches!(
                    header.opcode,
                    Opcode::DispatchPhase | Opcode::DispatchControl
                );
                if reverse_dispatch != (header.storage_epoch != 0) {
                    return Err(WireError::InvalidSemantics(
                        "request storage epoch does not match opcode direction",
                    ));
                }
                let transaction_required = matches!(
                    header.opcode,
                    Opcode::FetchPrepared | Opcode::Commit | Opcode::Abort
                );
                if transaction_required != (header.transaction_id != 0) {
                    return Err(WireError::InvalidSemantics(
                        "request transaction ID does not match opcode semantics",
                    ));
                }
            }
            PacketDirection::Response => {
                if header.flags & PACKET_FLAG_RESPONSE == 0 {
                    return Err(WireError::InvalidSemantics("response flag is not present"));
                }
                if header.status != PacketStatus::Ok && header.record_count != 0 {
                    return Err(WireError::InvalidSemantics(
                        "non-OK response contains records",
                    ));
                }

                let unchanged = header.flags & PACKET_FLAG_UNCHANGED != 0;
                let reset = header.flags & PACKET_FLAG_RESET_CACHES != 0;
                let fatal = header.flags & PACKET_FLAG_FATAL != 0;
                if unchanged
                    && (header.opcode != Opcode::Fetch
                        || header.status != PacketStatus::Ok
                        || reset
                        || fatal
                        || header.record_count != 0
                        || header.payload_length != 0
                        || header.used_bytes != PACKET_HEADER_BYTES as u32)
                {
                    return Err(WireError::InvalidSemantics(
                        "UNCHANGED is only valid for an empty successful FETCH response",
                    ));
                }
                if reset && (header.status != PacketStatus::Ok || unchanged || fatal) {
                    return Err(WireError::InvalidSemantics(
                        "RESET_CACHES is only valid on a non-fatal successful response",
                    ));
                }
                let fatal_status = matches!(
                    header.status,
                    PacketStatus::RevisionConflict
                        | PacketStatus::FatalManaged
                        | PacketStatus::AccessViolation
                        | PacketStatus::Internal
                );
                if fatal {
                    if !matches!(
                        header.status,
                        PacketStatus::RevisionConflict
                            | PacketStatus::FatalManaged
                            | PacketStatus::AccessViolation
                            | PacketStatus::Internal
                    ) || header.record_count != 0
                        || header.payload_length == 0
                    {
                        return Err(WireError::InvalidSemantics(
                            "FATAL requires a fatal status, no records, and UTF-8 detail",
                        ));
                    }
                    self.utf8(header.payload_offset, header.payload_length, "fatal detail")?;
                } else if fatal_status {
                    return Err(WireError::InvalidSemantics(
                        "fatal response status is missing the FATAL flag",
                    ));
                }

                if header.status == PacketStatus::BufferTooSmall
                    && (header.used_bytes != PACKET_HEADER_BYTES as u32
                        || header.required_bytes as usize <= self.packet.len()
                        || header.record_count != 0
                        || header.payload_length != 0)
                {
                    return Err(WireError::InvalidSemantics(
                        "BUFFER_TOO_SMALL must contain only a header and an exact larger requirement",
                    ));
                }
                if header.status != PacketStatus::BufferTooSmall
                    && header.required_bytes != header.used_bytes
                {
                    return Err(WireError::InvalidSemantics(
                        "non-BUFFER_TOO_SMALL response required_bytes must equal used_bytes",
                    ));
                }
                if header.status != PacketStatus::Ok
                    && header.status != PacketStatus::BufferTooSmall
                {
                    if header.payload_length == 0 {
                        return Err(WireError::InvalidSemantics(
                            "error response is missing UTF-8 detail",
                        ));
                    } else {
                        let expected_used = (PACKET_HEADER_BYTES as u32)
                            .checked_add(header.payload_length)
                            .ok_or(WireError::RangeOverflow {
                                field: "error detail",
                            })?;
                        if header.payload_offset != PACKET_HEADER_BYTES as u32
                            || header.used_bytes != expected_used
                        {
                            return Err(WireError::InvalidSemantics(
                                "error response detail must canonically follow the header",
                            ));
                        }
                        self.utf8(header.payload_offset, header.payload_length, "error detail")?;
                    }
                }
            }
        }
        Ok(())
    }
}

pub struct PacketBuilder<'a> {
    packet: &'a mut [u8],
    header: PacketHeader,
    cursor: usize,
    ranges: Vec<WireRange>,
}

impl<'a> PacketBuilder<'a> {
    pub fn new(packet: &'a mut [u8], opcode: Opcode, request_id: u64) -> WireResult<Self> {
        ensure_packet_bytes(packet.len())?;
        if packet.len() < PACKET_HEADER_BYTES {
            return Err(WireError::BufferTooSmall {
                required: PACKET_HEADER_BYTES,
                capacity: packet.len(),
            });
        }
        packet.fill(0);
        Ok(Self {
            packet,
            header: PacketHeader::request(opcode, request_id),
            cursor: PACKET_HEADER_BYTES,
            ranges: Vec::new(),
        })
    }

    pub const fn header(&self) -> PacketHeader {
        self.header
    }

    pub fn header_mut(&mut self) -> &mut PacketHeader {
        &mut self.header
    }

    pub fn append_bytes(&mut self, bytes: &[u8], field: &'static str) -> WireResult<WireRange> {
        if bytes.is_empty() {
            return WireRange::bytes(0, 0, field);
        }
        let offset = aligned(self.cursor)?;
        let end = offset
            .checked_add(bytes.len())
            .ok_or(WireError::RangeOverflow { field })?;
        ensure_packet_bytes(end)?;
        if end > self.packet.len() {
            return Err(WireError::BufferTooSmall {
                required: end,
                capacity: self.packet.len(),
            });
        }
        self.packet[offset..end].copy_from_slice(bytes);
        self.cursor = end;
        let range = WireRange::bytes(
            u32::try_from(offset).map_err(|_| WireError::RangeOverflow { field })?,
            u32::try_from(bytes.len()).map_err(|_| WireError::RangeOverflow { field })?,
            field,
        )?;
        self.ranges.push(range);
        Ok(range)
    }

    pub fn append_records<R: WireRecord>(
        &mut self,
        records: &[R],
        field: &'static str,
    ) -> WireResult<WireRange> {
        if records.is_empty() {
            return WireRange::records::<R>(0, 0, field);
        }
        let offset = aligned(self.cursor)?;
        let length = records
            .len()
            .checked_mul(R::SIZE)
            .ok_or(WireError::RangeOverflow { field })?;
        let end = offset
            .checked_add(length)
            .ok_or(WireError::RangeOverflow { field })?;
        ensure_packet_bytes(end)?;
        if end > self.packet.len() {
            return Err(WireError::BufferTooSmall {
                required: end,
                capacity: self.packet.len(),
            });
        }
        for (index, record) in records.iter().enumerate() {
            let start = offset + index * R::SIZE;
            record.encode(&mut self.packet[start..start + R::SIZE])?;
        }
        self.cursor = end;
        let range = WireRange::records::<R>(
            u32::try_from(offset).map_err(|_| WireError::RangeOverflow { field })?,
            u32::try_from(records.len()).map_err(|_| WireError::RangeOverflow { field })?,
            field,
        )?;
        self.ranges.push(range);
        Ok(range)
    }

    pub fn set_top_level_records(&mut self, range: WireRange, count: u32) -> WireResult<()> {
        validate_offset_pair(range.offset, count, "top-level records")?;
        self.header.records_offset = range.offset;
        self.header.record_count = count;
        Ok(())
    }

    pub fn set_byte_payload(&mut self, range: WireRange) {
        self.header.payload_offset = range.offset;
        self.header.payload_length = range.length;
    }

    pub fn finish(mut self) -> WireResult<usize> {
        self.header.used_bytes =
            u32::try_from(self.cursor).map_err(|_| WireError::RangeOverflow { field: "packet" })?;
        if self.header.flags & PACKET_FLAG_RESPONSE != 0
            && self.header.status != PacketStatus::BufferTooSmall
        {
            self.header.required_bytes = self.header.used_bytes;
        }
        self.header.encode(self.packet)?;
        let view = PacketView::decode(self.packet)?;
        view.validate_canonical_ranges(&self.ranges)?;
        Ok(self.cursor)
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct OwnerKey {
    pub owner_kind: OwnerKind,
    pub entity_bits: u64,
    pub concrete_type_id: u64,
    pub layout_id: u64,
    pub table_owner_id: u64,
    pub reference_id: u64,
}

impl OwnerKey {
    pub const SIZE: usize = 48;

    pub fn script(
        entity_bits: u64,
        script_type_id: u64,
        layout_id: u64,
        attachment_identity: u64,
    ) -> WireResult<Self> {
        let owner = Self {
            owner_kind: OwnerKind::Script,
            entity_bits,
            concrete_type_id: script_type_id,
            layout_id,
            table_owner_id: attachment_identity,
            reference_id: 0,
        };
        owner.validate()?;
        Ok(owner)
    }

    pub fn reference(
        entity_bits: u64,
        concrete_type_id: u64,
        layout_id: u64,
        table_owner_id: u64,
        reference_id: u64,
    ) -> WireResult<Self> {
        let owner = Self {
            owner_kind: OwnerKind::Reference,
            entity_bits,
            concrete_type_id,
            layout_id,
            table_owner_id,
            reference_id,
        };
        owner.validate()?;
        Ok(owner)
    }

    pub fn validate(&self) -> WireResult<()> {
        if self.entity_bits == 0 {
            return Err(WireError::InvalidOwnerKey("entity bits are zero"));
        }
        if self.concrete_type_id == 0 {
            return Err(WireError::InvalidOwnerKey(
                "concrete/script type ID is zero",
            ));
        }
        if self.layout_id == 0 {
            return Err(WireError::InvalidOwnerKey("layout ID is zero"));
        }
        match self.owner_kind {
            OwnerKind::Script => {
                if self.table_owner_id == 0 {
                    return Err(WireError::InvalidOwnerKey(
                        "script owner attachment identity is zero",
                    ));
                }
                if self.reference_id != 0 {
                    return Err(WireError::InvalidOwnerKey(
                        "script owner has a reference ID",
                    ));
                }
            }
            OwnerKind::Reference => {
                if self.table_owner_id == 0 || self.reference_id == 0 {
                    return Err(WireError::InvalidOwnerKey(
                        "reference owner identity contains zero",
                    ));
                }
            }
        }
        Ok(())
    }
}

impl WireRecord for OwnerKey {
    const SIZE: usize = Self::SIZE;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        validate_zero(bytes, 4, 4, "OwnerKey.reserved")?;
        let owner = Self {
            owner_kind: OwnerKind::try_from(read_u32(bytes, 0)?)?,
            entity_bits: read_u64(bytes, 8)?,
            concrete_type_id: read_u64(bytes, 16)?,
            layout_id: read_u64(bytes, 24)?,
            table_owner_id: read_u64(bytes, 32)?,
            reference_id: read_u64(bytes, 40)?,
        };
        owner.validate()?;
        Ok(owner)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u32(bytes, 0, self.owner_kind.into())?;
        write_u64(bytes, 8, self.entity_bits)?;
        write_u64(bytes, 16, self.concrete_type_id)?;
        write_u64(bytes, 24, self.layout_id)?;
        write_u64(bytes, 32, self.table_owner_id)?;
        write_u64(bytes, 40, self.reference_id)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FetchQuery {
    pub owner: OwnerKey,
    pub known_owner_revision: u64,
    pub field_ids_offset: u32,
    pub field_count: u16,
    pub flags: u16,
}

impl WireRecord for FetchQuery {
    const SIZE: usize = 64;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let field_ids_offset = read_u32(bytes, 56)?;
        let field_count = read_u16(bytes, 60)?;
        validate_offset_pair(
            field_ids_offset,
            u32::from(field_count),
            "FetchQuery.field_ids",
        )?;
        ensure_limit(LimitKind::FetchQueries, usize::from(field_count))?;
        let flags = read_u16(bytes, 62)?;
        validate_known_flags(
            u64::from(flags),
            u64::from(FETCH_KNOWN_FLAGS),
            "fetch query",
        )?;
        Ok(Self {
            owner: OwnerKey::decode(bytes)?,
            known_owner_revision: read_u64(bytes, 48)?,
            field_ids_offset,
            field_count,
            flags,
        })
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        validate_offset_pair(
            self.field_ids_offset,
            u32::from(self.field_count),
            "FetchQuery.field_ids",
        )?;
        ensure_limit(LimitKind::FetchQueries, usize::from(self.field_count))?;
        validate_known_flags(
            u64::from(self.flags),
            u64::from(FETCH_KNOWN_FLAGS),
            "fetch query",
        )?;
        let bytes = record_output(bytes, Self::SIZE)?;
        self.owner.encode(bytes)?;
        write_u64(bytes, 48, self.known_owner_revision)?;
        write_u32(bytes, 56, self.field_ids_offset)?;
        write_u16(bytes, 60, self.field_count)?;
        write_u16(bytes, 62, self.flags)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OwnerSnapshot {
    pub owner: OwnerKey,
    pub owner_revision: u64,
    pub fixed_revision: u64,
    pub graph_revision: u64,
    pub fixed_offset: u32,
    pub fixed_length: u32,
    pub dynamic_records_offset: u32,
    pub dynamic_record_count: u32,
    pub resolved_references_offset: u32,
    pub resolved_reference_count: u32,
    pub canonical_name_offset: u32,
    pub canonical_name_length: u32,
}

impl WireRecord for OwnerSnapshot {
    const SIZE: usize = 104;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            owner: OwnerKey::decode(bytes)?,
            owner_revision: read_u64(bytes, 48)?,
            fixed_revision: read_u64(bytes, 56)?,
            graph_revision: read_u64(bytes, 64)?,
            fixed_offset: read_u32(bytes, 72)?,
            fixed_length: read_u32(bytes, 76)?,
            dynamic_records_offset: read_u32(bytes, 80)?,
            dynamic_record_count: read_u32(bytes, 84)?,
            resolved_references_offset: read_u32(bytes, 88)?,
            resolved_reference_count: read_u32(bytes, 92)?,
            canonical_name_offset: read_u32(bytes, 96)?,
            canonical_name_length: read_u32(bytes, 100)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        self.owner.encode(bytes)?;
        write_u64(bytes, 48, self.owner_revision)?;
        write_u64(bytes, 56, self.fixed_revision)?;
        write_u64(bytes, 64, self.graph_revision)?;
        write_u32(bytes, 72, self.fixed_offset)?;
        write_u32(bytes, 76, self.fixed_length)?;
        write_u32(bytes, 80, self.dynamic_records_offset)?;
        write_u32(bytes, 84, self.dynamic_record_count)?;
        write_u32(bytes, 88, self.resolved_references_offset)?;
        write_u32(bytes, 92, self.resolved_reference_count)?;
        write_u32(bytes, 96, self.canonical_name_offset)?;
        write_u32(bytes, 100, self.canonical_name_length)?;
        Ok(())
    }
}

impl OwnerSnapshot {
    fn validate(&self) -> WireResult<()> {
        self.owner.validate()?;
        validate_nonzero(self.owner_revision, "OwnerSnapshot.owner_revision")?;
        validate_nonzero(self.fixed_revision, "OwnerSnapshot.fixed_revision")?;
        validate_nonzero(self.graph_revision, "OwnerSnapshot.graph_revision")?;
        validate_offset_pair(self.fixed_offset, self.fixed_length, "OwnerSnapshot.fixed")?;
        ensure_limit(LimitKind::FixedBlobBytes, self.fixed_length as usize)?;
        validate_offset_pair(
            self.dynamic_records_offset,
            self.dynamic_record_count,
            "OwnerSnapshot.dynamic_records",
        )?;
        validate_offset_pair(
            self.resolved_references_offset,
            self.resolved_reference_count,
            "OwnerSnapshot.resolved_references",
        )?;
        ensure_limit(
            LimitKind::ResolvedReferenceOccurrences,
            self.resolved_reference_count as usize,
        )?;
        validate_offset_pair(
            self.canonical_name_offset,
            self.canonical_name_length,
            "OwnerSnapshot.canonical_name",
        )?;
        ensure_text_bytes(self.canonical_name_length as usize)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DynamicFieldRecord {
    pub field_id: u32,
    pub encoding: DynamicEncoding,
    pub flags: u16,
    pub field_revision: u64,
    pub data_offset: u32,
    pub data_length: u32,
}

impl WireRecord for DynamicFieldRecord {
    const SIZE: usize = 24;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            field_id: read_u32(bytes, 0)?,
            encoding: DynamicEncoding::try_from(read_u16(bytes, 4)?)?,
            flags: read_u16(bytes, 6)?,
            field_revision: read_u64(bytes, 8)?,
            data_offset: read_u32(bytes, 16)?,
            data_length: read_u32(bytes, 20)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u32(bytes, 0, self.field_id)?;
        write_u16(bytes, 4, self.encoding.into())?;
        write_u16(bytes, 6, self.flags)?;
        write_u64(bytes, 8, self.field_revision)?;
        write_u32(bytes, 16, self.data_offset)?;
        write_u32(bytes, 20, self.data_length)?;
        Ok(())
    }
}

impl DynamicFieldRecord {
    fn validate(&self) -> WireResult<()> {
        validate_nonzero(u64::from(self.field_id), "DynamicFieldRecord.field_id")?;
        validate_known_flags(
            u64::from(self.flags),
            u64::from(DYNAMIC_FIELD_KNOWN_FLAGS),
            "dynamic field",
        )?;
        validate_nonzero(self.field_revision, "DynamicFieldRecord.field_revision")?;
        validate_offset_pair(
            self.data_offset,
            self.data_length,
            "DynamicFieldRecord.data",
        )?;
        ensure_limit(LimitKind::DynamicFieldBytes, self.data_length as usize)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ResolvedReferenceRecord {
    pub occurrence_id: u32,
    pub field_id: u32,
    pub wire_offset: u32,
    pub role: ReferenceRole,
    pub flags: u16,
    pub reference_id: u64,
    pub table_owner_id: u64,
    pub concrete_type_id: u64,
    pub layout_id: u64,
    pub gc_handle: u64,
    pub canonical_name_offset: u32,
    pub canonical_name_length: u32,
}

impl WireRecord for ResolvedReferenceRecord {
    const SIZE: usize = 64;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            occurrence_id: read_u32(bytes, 0)?,
            field_id: read_u32(bytes, 4)?,
            wire_offset: read_u32(bytes, 8)?,
            role: ReferenceRole::try_from(read_u16(bytes, 12)?)?,
            flags: read_u16(bytes, 14)?,
            reference_id: read_u64(bytes, 16)?,
            table_owner_id: read_u64(bytes, 24)?,
            concrete_type_id: read_u64(bytes, 32)?,
            layout_id: read_u64(bytes, 40)?,
            gc_handle: read_u64(bytes, 48)?,
            canonical_name_offset: read_u32(bytes, 56)?,
            canonical_name_length: read_u32(bytes, 60)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u32(bytes, 0, self.occurrence_id)?;
        write_u32(bytes, 4, self.field_id)?;
        write_u32(bytes, 8, self.wire_offset)?;
        write_u16(bytes, 12, self.role.into())?;
        write_u16(bytes, 14, self.flags)?;
        write_u64(bytes, 16, self.reference_id)?;
        write_u64(bytes, 24, self.table_owner_id)?;
        write_u64(bytes, 32, self.concrete_type_id)?;
        write_u64(bytes, 40, self.layout_id)?;
        write_u64(bytes, 48, self.gc_handle)?;
        write_u32(bytes, 56, self.canonical_name_offset)?;
        write_u32(bytes, 60, self.canonical_name_length)?;
        Ok(())
    }
}

impl ResolvedReferenceRecord {
    fn validate(&self) -> WireResult<()> {
        validate_nonzero(
            u64::from(self.occurrence_id),
            "ResolvedReferenceRecord.occurrence_id",
        )?;
        validate_nonzero(u64::from(self.field_id), "ResolvedReferenceRecord.field_id")?;
        validate_known_flags(
            u64::from(self.flags),
            u64::from(RESOLVED_REFERENCE_KNOWN_FLAGS),
            "resolved reference",
        )?;
        validate_offset_pair(
            self.canonical_name_offset,
            self.canonical_name_length,
            "ResolvedReferenceRecord.canonical_name",
        )?;
        ensure_text_bytes(self.canonical_name_length as usize)?;
        if self.flags & RESOLVED_REFERENCE_FLAG_NULL != 0 {
            if self.flags != RESOLVED_REFERENCE_FLAG_NULL
                || self.reference_id != 0
                || self.table_owner_id != 0
                || self.concrete_type_id != 0
                || self.layout_id != 0
                || self.gc_handle != 0
                || self.canonical_name_offset != 0
                || self.canonical_name_length != 0
            {
                return Err(WireError::InvalidOwnerKey(
                    "null resolved reference contains target identity",
                ));
            }
            return Ok(());
        }
        validate_nonzero(self.reference_id, "ResolvedReferenceRecord.reference_id")?;
        validate_nonzero(
            self.table_owner_id,
            "ResolvedReferenceRecord.table_owner_id",
        )?;
        validate_nonzero(
            self.concrete_type_id,
            "ResolvedReferenceRecord.concrete_type_id",
        )?;
        validate_nonzero(self.layout_id, "ResolvedReferenceRecord.layout_id")?;
        if (self.flags & RESOLVED_REFERENCE_FLAG_HANDLE_PRESENT != 0) != (self.gc_handle != 0) {
            return Err(WireError::InvalidOwnerKey(
                "resolved reference handle flag does not match handle",
            ));
        }
        if (self.flags & RESOLVED_REFERENCE_FLAG_NAME_PRESENT != 0)
            != (self.canonical_name_length != 0)
        {
            return Err(WireError::InvalidOwnerKey(
                "resolved reference name flag does not match name",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PatchOwnerRecord {
    pub owner: OwnerKey,
    pub expected_owner_revision: u64,
    pub patches_offset: u32,
    pub patch_count: u32,
}

impl WireRecord for PatchOwnerRecord {
    const SIZE: usize = 64;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            owner: OwnerKey::decode(bytes)?,
            expected_owner_revision: read_u64(bytes, 48)?,
            patches_offset: read_u32(bytes, 56)?,
            patch_count: read_u32(bytes, 60)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        self.owner.encode(bytes)?;
        write_u64(bytes, 48, self.expected_owner_revision)?;
        write_u32(bytes, 56, self.patches_offset)?;
        write_u32(bytes, 60, self.patch_count)?;
        Ok(())
    }
}

impl PatchOwnerRecord {
    fn validate(&self) -> WireResult<()> {
        self.owner.validate()?;
        validate_nonzero(
            self.expected_owner_revision,
            "PatchOwnerRecord.expected_owner_revision",
        )?;
        validate_offset_pair(
            self.patches_offset,
            self.patch_count,
            "PatchOwnerRecord.patches",
        )?;
        ensure_limit(LimitKind::MutationPatches, self.patch_count as usize)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NonReferencePatch {
    pub field_id: u32,
    pub flags: u32,
    pub expected_field_revision: u64,
    pub value_offset: u32,
    pub value_length: u32,
}

impl WireRecord for NonReferencePatch {
    const SIZE: usize = 32;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        validate_zero(bytes, 24, 8, "NonReferencePatch.reserved")?;
        let result = Self {
            field_id: read_u32(bytes, 0)?,
            flags: read_u32(bytes, 4)?,
            expected_field_revision: read_u64(bytes, 8)?,
            value_offset: read_u32(bytes, 16)?,
            value_length: read_u32(bytes, 20)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u32(bytes, 0, self.field_id)?;
        write_u32(bytes, 4, self.flags)?;
        write_u64(bytes, 8, self.expected_field_revision)?;
        write_u32(bytes, 16, self.value_offset)?;
        write_u32(bytes, 20, self.value_length)?;
        Ok(())
    }
}

impl NonReferencePatch {
    fn validate(&self) -> WireResult<()> {
        validate_nonzero(u64::from(self.field_id), "NonReferencePatch.field_id")?;
        if self.flags != 0 {
            return Err(WireError::UnknownFlags {
                field: "non-reference patch",
                flags: u64::from(self.flags),
                known: 0,
            });
        }
        validate_nonzero(
            self.expected_field_revision,
            "NonReferencePatch.expected_field_revision",
        )?;
        validate_offset_pair(
            self.value_offset,
            self.value_length,
            "NonReferencePatch.value",
        )?;
        ensure_limit(LimitKind::DynamicFieldBytes, self.value_length as usize)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PatchResult {
    pub field_id: u32,
    pub field_revision: u64,
}

impl WireRecord for PatchResult {
    const SIZE: usize = 16;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        validate_zero(bytes, 4, 4, "PatchResult.reserved")?;
        let result = Self {
            field_id: read_u32(bytes, 0)?,
            field_revision: read_u64(bytes, 8)?,
        };
        validate_nonzero(u64::from(result.field_id), "PatchResult.field_id")?;
        validate_nonzero(result.field_revision, "PatchResult.field_revision")?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        validate_nonzero(u64::from(self.field_id), "PatchResult.field_id")?;
        validate_nonzero(self.field_revision, "PatchResult.field_revision")?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u32(bytes, 0, self.field_id)?;
        write_u64(bytes, 8, self.field_revision)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OwnerRevisionRecord {
    pub owner: OwnerKey,
    pub owner_revision: u64,
    pub fixed_revision: u64,
    pub graph_revision: u64,
    pub patch_results_offset: u32,
    pub patch_result_count: u32,
}

impl WireRecord for OwnerRevisionRecord {
    const SIZE: usize = 80;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            owner: OwnerKey::decode(bytes)?,
            owner_revision: read_u64(bytes, 48)?,
            fixed_revision: read_u64(bytes, 56)?,
            graph_revision: read_u64(bytes, 64)?,
            patch_results_offset: read_u32(bytes, 72)?,
            patch_result_count: read_u32(bytes, 76)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        self.owner.encode(bytes)?;
        write_u64(bytes, 48, self.owner_revision)?;
        write_u64(bytes, 56, self.fixed_revision)?;
        write_u64(bytes, 64, self.graph_revision)?;
        write_u32(bytes, 72, self.patch_results_offset)?;
        write_u32(bytes, 76, self.patch_result_count)?;
        Ok(())
    }
}

impl OwnerRevisionRecord {
    fn validate(&self) -> WireResult<()> {
        self.owner.validate()?;
        validate_nonzero(self.owner_revision, "OwnerRevisionRecord.owner_revision")?;
        validate_nonzero(self.fixed_revision, "OwnerRevisionRecord.fixed_revision")?;
        validate_nonzero(self.graph_revision, "OwnerRevisionRecord.graph_revision")?;
        validate_offset_pair(
            self.patch_results_offset,
            self.patch_result_count,
            "OwnerRevisionRecord.patch_results",
        )?;
        ensure_limit(LimitKind::MutationPatches, self.patch_result_count as usize)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InstallHandleRecord {
    pub owner: OwnerKey,
    pub expected_graph_revision: u64,
    pub candidate_gc_handle: u64,
}

impl WireRecord for InstallHandleRecord {
    const SIZE: usize = 64;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            owner: OwnerKey::decode(bytes)?,
            expected_graph_revision: read_u64(bytes, 48)?,
            candidate_gc_handle: read_u64(bytes, 56)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        self.owner.encode(bytes)?;
        write_u64(bytes, 48, self.expected_graph_revision)?;
        write_u64(bytes, 56, self.candidate_gc_handle)?;
        Ok(())
    }
}

impl InstallHandleRecord {
    fn validate(&self) -> WireResult<()> {
        if self.owner.owner_kind != OwnerKind::Reference {
            return Err(WireError::InvalidOwnerKey(
                "handle installation requires a reference owner",
            ));
        }
        self.owner.validate()?;
        validate_nonzero(
            self.expected_graph_revision,
            "InstallHandleRecord.expected_graph_revision",
        )?;
        validate_nonzero(
            self.candidate_gc_handle,
            "InstallHandleRecord.candidate_gc_handle",
        )?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InstallHandleResult {
    pub winner_gc_handle: u64,
    pub graph_revision: u64,
    pub flags: u32,
}

impl WireRecord for InstallHandleResult {
    const SIZE: usize = 24;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            winner_gc_handle: read_u64(bytes, 0)?,
            graph_revision: read_u64(bytes, 8)?,
            flags: read_u32(bytes, 16)?,
        };
        validate_zero(bytes, 20, 4, "InstallHandleResult.reserved")?;
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u64(bytes, 0, self.winner_gc_handle)?;
        write_u64(bytes, 8, self.graph_revision)?;
        write_u32(bytes, 16, self.flags)?;
        Ok(())
    }
}

impl InstallHandleResult {
    fn validate(&self) -> WireResult<()> {
        validate_nonzero(
            self.winner_gc_handle,
            "InstallHandleResult.winner_gc_handle",
        )?;
        validate_nonzero(self.graph_revision, "InstallHandleResult.graph_revision")?;
        validate_known_flags(
            u64::from(self.flags),
            u64::from(INSTALL_HANDLE_RESULT_KNOWN_FLAGS),
            "install handle result",
        )?;
        if self.flags.count_ones() != 1 {
            return Err(WireError::UnknownFlags {
                field: "install handle result outcome",
                flags: u64::from(self.flags),
                known: u64::from(INSTALL_HANDLE_RESULT_KNOWN_FLAGS),
            });
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PrepareSourceRecord {
    pub owner: OwnerKey,
    pub expected_owner_revision: u64,
    pub expected_graph_revision: u64,
    pub external_table_owner_id: u64,
    pub patches_offset: u32,
    pub patch_count: u32,
    pub nodes_offset: u32,
    pub node_count: u32,
    pub node_fields_offset: u32,
    pub node_field_count: u32,
}

impl WireRecord for PrepareSourceRecord {
    const SIZE: usize = 96;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            owner: OwnerKey::decode(bytes)?,
            expected_owner_revision: read_u64(bytes, 48)?,
            expected_graph_revision: read_u64(bytes, 56)?,
            external_table_owner_id: read_u64(bytes, 64)?,
            patches_offset: read_u32(bytes, 72)?,
            patch_count: read_u32(bytes, 76)?,
            nodes_offset: read_u32(bytes, 80)?,
            node_count: read_u32(bytes, 84)?,
            node_fields_offset: read_u32(bytes, 88)?,
            node_field_count: read_u32(bytes, 92)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        self.owner.encode(bytes)?;
        write_u64(bytes, 48, self.expected_owner_revision)?;
        write_u64(bytes, 56, self.expected_graph_revision)?;
        write_u64(bytes, 64, self.external_table_owner_id)?;
        write_u32(bytes, 72, self.patches_offset)?;
        write_u32(bytes, 76, self.patch_count)?;
        write_u32(bytes, 80, self.nodes_offset)?;
        write_u32(bytes, 84, self.node_count)?;
        write_u32(bytes, 88, self.node_fields_offset)?;
        write_u32(bytes, 92, self.node_field_count)?;
        Ok(())
    }
}

impl PrepareSourceRecord {
    fn validate(&self) -> WireResult<()> {
        self.owner.validate()?;
        validate_nonzero(
            self.expected_owner_revision,
            "PrepareSourceRecord.expected_owner_revision",
        )?;
        validate_nonzero(
            self.expected_graph_revision,
            "PrepareSourceRecord.expected_graph_revision",
        )?;
        validate_offset_pair(
            self.patches_offset,
            self.patch_count,
            "PrepareSourceRecord.patches",
        )?;
        validate_offset_pair(
            self.nodes_offset,
            self.node_count,
            "PrepareSourceRecord.nodes",
        )?;
        validate_offset_pair(
            self.node_fields_offset,
            self.node_field_count,
            "PrepareSourceRecord.node_fields",
        )?;
        ensure_limit(LimitKind::MutationPatches, self.patch_count as usize)?;
        ensure_limit(LimitKind::AdoptedNodes, self.node_count as usize)?;
        ensure_limit(LimitKind::NodeFields, self.node_field_count as usize)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MutationPatch {
    pub field_id: u32,
    pub flags: u32,
    pub expected_field_revision: u64,
    pub replacement_offset: u32,
    pub replacement_length: u32,
}

impl WireRecord for MutationPatch {
    const SIZE: usize = 32;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        validate_zero(bytes, 24, 8, "MutationPatch.reserved")?;
        let result = Self {
            field_id: read_u32(bytes, 0)?,
            flags: read_u32(bytes, 4)?,
            expected_field_revision: read_u64(bytes, 8)?,
            replacement_offset: read_u32(bytes, 16)?,
            replacement_length: read_u32(bytes, 20)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u32(bytes, 0, self.field_id)?;
        write_u32(bytes, 4, self.flags)?;
        write_u64(bytes, 8, self.expected_field_revision)?;
        write_u32(bytes, 16, self.replacement_offset)?;
        write_u32(bytes, 20, self.replacement_length)?;
        Ok(())
    }
}

impl MutationPatch {
    fn validate(&self) -> WireResult<()> {
        validate_nonzero(u64::from(self.field_id), "MutationPatch.field_id")?;
        validate_known_flags(
            u64::from(self.flags),
            u64::from(PATCH_KNOWN_FLAGS),
            "mutation patch",
        )?;
        validate_nonzero(
            self.expected_field_revision,
            "MutationPatch.expected_field_revision",
        )?;
        validate_offset_pair(
            self.replacement_offset,
            self.replacement_length,
            "MutationPatch.replacement",
        )?;
        ensure_limit(
            LimitKind::DynamicFieldBytes,
            self.replacement_length as usize,
        )?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AdoptionNode {
    pub local_reference_id: u32,
    pub dynamic_start: u32,
    pub concrete_type_id: u64,
    pub expected_layout_id: u64,
    pub fixed_offset: u32,
    pub fixed_length: u32,
    pub dynamic_count: u32,
}

impl WireRecord for AdoptionNode {
    const SIZE: usize = 40;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        validate_zero(bytes, 36, 4, "AdoptionNode.reserved")?;
        let result = Self {
            local_reference_id: read_u32(bytes, 0)?,
            dynamic_start: read_u32(bytes, 4)?,
            concrete_type_id: read_u64(bytes, 8)?,
            expected_layout_id: read_u64(bytes, 16)?,
            fixed_offset: read_u32(bytes, 24)?,
            fixed_length: read_u32(bytes, 28)?,
            dynamic_count: read_u32(bytes, 32)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u32(bytes, 0, self.local_reference_id)?;
        write_u32(bytes, 4, self.dynamic_start)?;
        write_u64(bytes, 8, self.concrete_type_id)?;
        write_u64(bytes, 16, self.expected_layout_id)?;
        write_u32(bytes, 24, self.fixed_offset)?;
        write_u32(bytes, 28, self.fixed_length)?;
        write_u32(bytes, 32, self.dynamic_count)?;
        Ok(())
    }
}

impl AdoptionNode {
    fn validate(&self) -> WireResult<()> {
        validate_nonzero(
            u64::from(self.local_reference_id),
            "AdoptionNode.local_reference_id",
        )?;
        validate_nonzero(self.concrete_type_id, "AdoptionNode.concrete_type_id")?;
        validate_nonzero(self.expected_layout_id, "AdoptionNode.expected_layout_id")?;
        validate_offset_pair(self.fixed_offset, self.fixed_length, "AdoptionNode.fixed")?;
        ensure_limit(LimitKind::FixedBlobBytes, self.fixed_length as usize)?;
        ensure_limit(LimitKind::NodeFields, self.dynamic_count as usize)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AdoptionField {
    pub local_reference_id: u32,
    pub field_id: u32,
    pub data_offset: u32,
    pub data_length: u32,
    pub flags: u32,
}

impl WireRecord for AdoptionField {
    const SIZE: usize = 24;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        validate_zero(bytes, 20, 4, "AdoptionField.reserved")?;
        let result = Self {
            local_reference_id: read_u32(bytes, 0)?,
            field_id: read_u32(bytes, 4)?,
            data_offset: read_u32(bytes, 8)?,
            data_length: read_u32(bytes, 12)?,
            flags: read_u32(bytes, 16)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u32(bytes, 0, self.local_reference_id)?;
        write_u32(bytes, 4, self.field_id)?;
        write_u32(bytes, 8, self.data_offset)?;
        write_u32(bytes, 12, self.data_length)?;
        write_u32(bytes, 16, self.flags)?;
        Ok(())
    }
}

impl AdoptionField {
    fn validate(&self) -> WireResult<()> {
        validate_nonzero(
            u64::from(self.local_reference_id),
            "AdoptionField.local_reference_id",
        )?;
        validate_nonzero(u64::from(self.field_id), "AdoptionField.field_id")?;
        if self.flags != 0 {
            return Err(WireError::UnknownFlags {
                field: "adoption field",
                flags: u64::from(self.flags),
                known: 0,
            });
        }
        validate_offset_pair(self.data_offset, self.data_length, "AdoptionField.data")?;
        ensure_limit(LimitKind::DynamicFieldBytes, self.data_length as usize)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PrepareReceipt {
    pub plan_digest: Digest128,
    pub fetch_prepared_required_bytes: u32,
    pub adoption_count: u32,
    pub retirement_count: u32,
    pub flags: u32,
    pub expiry_dispatch_serial: u64,
    pub predicted_owner_revision: u64,
}

impl WireRecord for PrepareReceipt {
    const SIZE: usize = 48;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            plan_digest: Digest128::decode(bytes)?,
            fetch_prepared_required_bytes: read_u32(bytes, 16)?,
            adoption_count: read_u32(bytes, 20)?,
            retirement_count: read_u32(bytes, 24)?,
            flags: read_u32(bytes, 28)?,
            expiry_dispatch_serial: read_u64(bytes, 32)?,
            predicted_owner_revision: read_u64(bytes, 40)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        self.plan_digest.encode(bytes)?;
        write_u32(bytes, 16, self.fetch_prepared_required_bytes)?;
        write_u32(bytes, 20, self.adoption_count)?;
        write_u32(bytes, 24, self.retirement_count)?;
        write_u32(bytes, 28, self.flags)?;
        write_u64(bytes, 32, self.expiry_dispatch_serial)?;
        write_u64(bytes, 40, self.predicted_owner_revision)?;
        Ok(())
    }
}

impl PrepareReceipt {
    fn validate(&self) -> WireResult<()> {
        if self.plan_digest.is_zero() {
            return Err(WireError::ZeroValue {
                field: "PrepareReceipt.plan_digest",
            });
        }
        ensure_packet_bytes(self.fetch_prepared_required_bytes as usize)?;
        ensure_limit(LimitKind::AdoptedNodes, self.adoption_count as usize)?;
        ensure_limit(
            LimitKind::ResolvedReferenceOccurrences,
            self.retirement_count as usize,
        )?;
        validate_known_flags(
            u64::from(self.flags),
            u64::from(PREPARE_RECEIPT_KNOWN_FLAGS),
            "prepare receipt",
        )?;
        if self.flags & PREPARE_RECEIPT_FLAG_CREATED_TABLE != 0
            && self.flags & PREPARE_RECEIPT_FLAG_NO_TABLE != 0
        {
            return Err(WireError::InvalidSemantics(
                "prepare receipt cannot both create and omit a table",
            ));
        }
        if (self.flags & PREPARE_RECEIPT_FLAG_HAS_RETIREMENTS != 0) != (self.retirement_count != 0)
        {
            return Err(WireError::InvalidSemantics(
                "prepare receipt retirement flag does not match its count",
            ));
        }
        validate_nonzero(
            self.expiry_dispatch_serial,
            "PrepareReceipt.expiry_dispatch_serial",
        )?;
        validate_nonzero(
            self.predicted_owner_revision,
            "PrepareReceipt.predicted_owner_revision",
        )?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PreparedPlanHeader {
    pub plan_digest: Digest128,
    pub adoptions_offset: u32,
    pub adoption_count: u32,
    pub retirements_offset: u32,
    pub retirement_count: u32,
}

impl WireRecord for PreparedPlanHeader {
    const SIZE: usize = 32;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            plan_digest: Digest128::decode(bytes)?,
            adoptions_offset: read_u32(bytes, 16)?,
            adoption_count: read_u32(bytes, 20)?,
            retirements_offset: read_u32(bytes, 24)?,
            retirement_count: read_u32(bytes, 28)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        self.plan_digest.encode(bytes)?;
        write_u32(bytes, 16, self.adoptions_offset)?;
        write_u32(bytes, 20, self.adoption_count)?;
        write_u32(bytes, 24, self.retirements_offset)?;
        write_u32(bytes, 28, self.retirement_count)?;
        Ok(())
    }
}

impl PreparedPlanHeader {
    fn validate(&self) -> WireResult<()> {
        if self.plan_digest.is_zero() {
            return Err(WireError::ZeroValue {
                field: "PreparedPlanHeader.plan_digest",
            });
        }
        validate_offset_pair(
            self.adoptions_offset,
            self.adoption_count,
            "PreparedPlanHeader.adoptions",
        )?;
        validate_offset_pair(
            self.retirements_offset,
            self.retirement_count,
            "PreparedPlanHeader.retirements",
        )?;
        ensure_limit(LimitKind::AdoptedNodes, self.adoption_count as usize)?;
        ensure_limit(
            LimitKind::ResolvedReferenceOccurrences,
            self.retirement_count as usize,
        )?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AdoptionIdentity {
    pub local_reference_id: u32,
    pub table_owner_id: u64,
    pub final_reference_id: u64,
    pub concrete_type_id: u64,
    pub layout_id: u64,
}

impl WireRecord for AdoptionIdentity {
    const SIZE: usize = 40;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        validate_zero(bytes, 4, 4, "AdoptionIdentity.reserved")?;
        let result = Self {
            local_reference_id: read_u32(bytes, 0)?,
            table_owner_id: read_u64(bytes, 8)?,
            final_reference_id: read_u64(bytes, 16)?,
            concrete_type_id: read_u64(bytes, 24)?,
            layout_id: read_u64(bytes, 32)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u32(bytes, 0, self.local_reference_id)?;
        write_u64(bytes, 8, self.table_owner_id)?;
        write_u64(bytes, 16, self.final_reference_id)?;
        write_u64(bytes, 24, self.concrete_type_id)?;
        write_u64(bytes, 32, self.layout_id)?;
        Ok(())
    }
}

impl AdoptionIdentity {
    fn validate(&self) -> WireResult<()> {
        validate_nonzero(
            u64::from(self.local_reference_id),
            "AdoptionIdentity.local_reference_id",
        )?;
        validate_nonzero(self.table_owner_id, "AdoptionIdentity.table_owner_id")?;
        validate_nonzero(
            self.final_reference_id,
            "AdoptionIdentity.final_reference_id",
        )?;
        validate_nonzero(self.concrete_type_id, "AdoptionIdentity.concrete_type_id")?;
        validate_nonzero(self.layout_id, "AdoptionIdentity.layout_id")?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RetirementIdentity {
    pub table_owner_id: u64,
    pub reference_id: u64,
    pub concrete_type_id: u64,
    pub layout_id: u64,
    pub gc_handle: u64,
    pub reason: u32,
}

impl WireRecord for RetirementIdentity {
    const SIZE: usize = 48;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        validate_zero(bytes, 44, 4, "RetirementIdentity.reserved")?;
        let result = Self {
            table_owner_id: read_u64(bytes, 0)?,
            reference_id: read_u64(bytes, 8)?,
            concrete_type_id: read_u64(bytes, 16)?,
            layout_id: read_u64(bytes, 24)?,
            gc_handle: read_u64(bytes, 32)?,
            reason: read_u32(bytes, 40)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u64(bytes, 0, self.table_owner_id)?;
        write_u64(bytes, 8, self.reference_id)?;
        write_u64(bytes, 16, self.concrete_type_id)?;
        write_u64(bytes, 24, self.layout_id)?;
        write_u64(bytes, 32, self.gc_handle)?;
        write_u32(bytes, 40, self.reason)?;
        Ok(())
    }
}

impl RetirementIdentity {
    fn validate(&self) -> WireResult<()> {
        validate_nonzero(self.table_owner_id, "RetirementIdentity.table_owner_id")?;
        validate_nonzero(self.reference_id, "RetirementIdentity.reference_id")?;
        validate_nonzero(self.concrete_type_id, "RetirementIdentity.concrete_type_id")?;
        validate_nonzero(self.layout_id, "RetirementIdentity.layout_id")?;
        validate_nonzero(self.gc_handle, "RetirementIdentity.gc_handle")?;
        if self.reason > 4 {
            return Err(WireError::InvalidEnum {
                field: "retirement reason",
                value: u64::from(self.reason),
            });
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CommitBody {
    pub plan_digest: Digest128,
    pub retirement_ack_digest: Digest128,
    pub handles_offset: u32,
    pub handle_count: u32,
    pub validated_retirement_count: u32,
    pub flags: u32,
}

impl WireRecord for CommitBody {
    const SIZE: usize = 48;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            plan_digest: Digest128::decode(bytes)?,
            retirement_ack_digest: Digest128::decode(&bytes[16..])?,
            handles_offset: read_u32(bytes, 32)?,
            handle_count: read_u32(bytes, 36)?,
            validated_retirement_count: read_u32(bytes, 40)?,
            flags: read_u32(bytes, 44)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        self.plan_digest.encode(bytes)?;
        self.retirement_ack_digest.encode(&mut bytes[16..])?;
        write_u32(bytes, 32, self.handles_offset)?;
        write_u32(bytes, 36, self.handle_count)?;
        write_u32(bytes, 40, self.validated_retirement_count)?;
        write_u32(bytes, 44, self.flags)?;
        Ok(())
    }
}

impl CommitBody {
    fn validate(&self) -> WireResult<()> {
        if self.plan_digest.is_zero() {
            return Err(WireError::ZeroValue {
                field: "CommitBody.plan_digest",
            });
        }
        if self.retirement_ack_digest.is_zero() {
            return Err(WireError::ZeroValue {
                field: "CommitBody.retirement_ack_digest",
            });
        }
        validate_offset_pair(self.handles_offset, self.handle_count, "CommitBody.handles")?;
        ensure_limit(LimitKind::AdoptedNodes, self.handle_count as usize)?;
        ensure_limit(
            LimitKind::ResolvedReferenceOccurrences,
            self.validated_retirement_count as usize,
        )?;
        if self.flags != 0 {
            return Err(WireError::UnknownFlags {
                field: "commit body",
                flags: u64::from(self.flags),
                known: 0,
            });
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CommitHandleRecord {
    pub local_reference_id: u32,
    pub flags: u32,
    pub gc_handle: u64,
    pub table_owner_id: u64,
    pub final_reference_id: u64,
    pub concrete_type_id: u64,
    pub layout_id: u64,
}

impl WireRecord for CommitHandleRecord {
    const SIZE: usize = 48;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            local_reference_id: read_u32(bytes, 0)?,
            flags: read_u32(bytes, 4)?,
            gc_handle: read_u64(bytes, 8)?,
            table_owner_id: read_u64(bytes, 16)?,
            final_reference_id: read_u64(bytes, 24)?,
            concrete_type_id: read_u64(bytes, 32)?,
            layout_id: read_u64(bytes, 40)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u32(bytes, 0, self.local_reference_id)?;
        write_u32(bytes, 4, self.flags)?;
        write_u64(bytes, 8, self.gc_handle)?;
        write_u64(bytes, 16, self.table_owner_id)?;
        write_u64(bytes, 24, self.final_reference_id)?;
        write_u64(bytes, 32, self.concrete_type_id)?;
        write_u64(bytes, 40, self.layout_id)?;
        Ok(())
    }
}

impl CommitHandleRecord {
    fn validate(&self) -> WireResult<()> {
        validate_nonzero(
            u64::from(self.local_reference_id),
            "CommitHandleRecord.local_reference_id",
        )?;
        if self.flags != 0 {
            return Err(WireError::UnknownFlags {
                field: "commit handle",
                flags: u64::from(self.flags),
                known: 0,
            });
        }
        validate_nonzero(self.gc_handle, "CommitHandleRecord.gc_handle")?;
        validate_nonzero(self.table_owner_id, "CommitHandleRecord.table_owner_id")?;
        validate_nonzero(
            self.final_reference_id,
            "CommitHandleRecord.final_reference_id",
        )?;
        validate_nonzero(self.concrete_type_id, "CommitHandleRecord.concrete_type_id")?;
        validate_nonzero(self.layout_id, "CommitHandleRecord.layout_id")?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CommitReceipt {
    pub owner_revision: u64,
    pub fixed_revision: u64,
    pub graph_revision: u64,
    pub table_owner_id: u64,
    pub adopted_count: u32,
    pub retired_count: u32,
    pub terminal_digest: u64,
}

impl WireRecord for CommitReceipt {
    const SIZE: usize = 48;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            owner_revision: read_u64(bytes, 0)?,
            fixed_revision: read_u64(bytes, 8)?,
            graph_revision: read_u64(bytes, 16)?,
            table_owner_id: read_u64(bytes, 24)?,
            adopted_count: read_u32(bytes, 32)?,
            retired_count: read_u32(bytes, 36)?,
            terminal_digest: read_u64(bytes, 40)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u64(bytes, 0, self.owner_revision)?;
        write_u64(bytes, 8, self.fixed_revision)?;
        write_u64(bytes, 16, self.graph_revision)?;
        write_u64(bytes, 24, self.table_owner_id)?;
        write_u32(bytes, 32, self.adopted_count)?;
        write_u32(bytes, 36, self.retired_count)?;
        write_u64(bytes, 40, self.terminal_digest)?;
        Ok(())
    }
}

impl CommitReceipt {
    fn validate(&self) -> WireResult<()> {
        validate_nonzero(self.owner_revision, "CommitReceipt.owner_revision")?;
        validate_nonzero(self.fixed_revision, "CommitReceipt.fixed_revision")?;
        validate_nonzero(self.graph_revision, "CommitReceipt.graph_revision")?;
        if self.adopted_count != 0 || self.retired_count != 0 {
            validate_nonzero(self.table_owner_id, "CommitReceipt.table_owner_id")?;
        }
        ensure_limit(LimitKind::AdoptedNodes, self.adopted_count as usize)?;
        ensure_limit(
            LimitKind::ResolvedReferenceOccurrences,
            self.retired_count as usize,
        )?;
        validate_nonzero(self.terminal_digest, "CommitReceipt.terminal_digest")?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DispatchPhaseRecord {
    pub phase: ScriptDispatchPhase,
    pub flags: u32,
    pub entries_offset: u32,
    pub entry_count: u32,
    pub dispatch_serial: u64,
    pub delta_seconds: f32,
}

impl WireRecord for DispatchPhaseRecord {
    const SIZE: usize = 32;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        validate_zero(bytes, 2, 2, "DispatchPhaseRecord.reserved0")?;
        validate_zero(bytes, 28, 4, "DispatchPhaseRecord.reserved1")?;
        let result = Self {
            phase: ScriptDispatchPhase::try_from(read_u16(bytes, 0)?)?,
            flags: read_u32(bytes, 4)?,
            entries_offset: read_u32(bytes, 8)?,
            entry_count: read_u32(bytes, 12)?,
            dispatch_serial: read_u64(bytes, 16)?,
            delta_seconds: f32::from_bits(read_u32(bytes, 24)?),
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u16(bytes, 0, self.phase.into())?;
        write_u32(bytes, 4, self.flags)?;
        write_u32(bytes, 8, self.entries_offset)?;
        write_u32(bytes, 12, self.entry_count)?;
        write_u64(bytes, 16, self.dispatch_serial)?;
        write_u32(bytes, 24, self.delta_seconds.to_bits())?;
        Ok(())
    }
}

impl DispatchPhaseRecord {
    fn validate(&self) -> WireResult<()> {
        if self.flags != 0 {
            return Err(WireError::UnknownFlags {
                field: "dispatch phase",
                flags: u64::from(self.flags),
                known: 0,
            });
        }
        validate_offset_pair(
            self.entries_offset,
            self.entry_count,
            "DispatchPhaseRecord.entries",
        )?;
        ensure_limit(LimitKind::PhaseEntries, self.entry_count as usize)?;
        validate_nonzero(self.dispatch_serial, "DispatchPhaseRecord.dispatch_serial")?;
        if !self.delta_seconds.is_finite() || self.delta_seconds < 0.0 {
            return Err(WireError::InvalidSemantics(
                "dispatch phase delta seconds must be finite and nonnegative",
            ));
        }
        Ok(())
    }

    pub fn validate_entries(&self, entries: &[DispatchPhaseEntry]) -> WireResult<()> {
        if entries.len() != self.entry_count as usize {
            return Err(WireError::InvalidSemantics(
                "dispatch phase entry count does not match the record",
            ));
        }
        if self.phase != ScriptDispatchPhase::Update
            && entries
                .iter()
                .any(|entry| entry.flags & PHASE_ENTRY_FLAG_START != 0)
        {
            return Err(WireError::InvalidSemantics(
                "START is only valid in the Update dispatch phase",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DispatchPhaseEntry {
    pub gc_handle: u64,
    pub entity_bits: u64,
    pub script_type_id: u64,
    pub flags: u32,
}

impl WireRecord for DispatchPhaseEntry {
    const SIZE: usize = 32;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        validate_zero(bytes, 28, 4, "DispatchPhaseEntry.reserved")?;
        let result = Self {
            gc_handle: read_u64(bytes, 0)?,
            entity_bits: read_u64(bytes, 8)?,
            script_type_id: read_u64(bytes, 16)?,
            flags: read_u32(bytes, 24)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u64(bytes, 0, self.gc_handle)?;
        write_u64(bytes, 8, self.entity_bits)?;
        write_u64(bytes, 16, self.script_type_id)?;
        write_u32(bytes, 24, self.flags)?;
        Ok(())
    }
}

impl DispatchPhaseEntry {
    fn validate(&self) -> WireResult<()> {
        validate_nonzero(self.gc_handle, "DispatchPhaseEntry.gc_handle")?;
        validate_nonzero(self.entity_bits, "DispatchPhaseEntry.entity_bits")?;
        validate_nonzero(self.script_type_id, "DispatchPhaseEntry.script_type_id")?;
        validate_known_flags(
            u64::from(self.flags),
            u64::from(PHASE_ENTRY_KNOWN_FLAGS),
            "dispatch phase entry",
        )?;
        if self.flags == 0 {
            return Err(WireError::ZeroValue {
                field: "DispatchPhaseEntry.flags",
            });
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DispatchControlRecord {
    pub control: ScriptDispatchControl,
    pub flags: u32,
    pub entries_offset: u32,
    pub entry_count: u32,
    pub dispatch_serial: u64,
    pub context_entity_bits: u64,
}

impl WireRecord for DispatchControlRecord {
    const SIZE: usize = 32;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        validate_zero(bytes, 2, 2, "DispatchControlRecord.reserved")?;
        let result = Self {
            control: ScriptDispatchControl::try_from(read_u16(bytes, 0)?)?,
            flags: read_u32(bytes, 4)?,
            entries_offset: read_u32(bytes, 8)?,
            entry_count: read_u32(bytes, 12)?,
            dispatch_serial: read_u64(bytes, 16)?,
            context_entity_bits: read_u64(bytes, 24)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u16(bytes, 0, self.control.into())?;
        write_u32(bytes, 4, self.flags)?;
        write_u32(bytes, 8, self.entries_offset)?;
        write_u32(bytes, 12, self.entry_count)?;
        write_u64(bytes, 16, self.dispatch_serial)?;
        write_u64(bytes, 24, self.context_entity_bits)?;
        Ok(())
    }
}

impl DispatchControlRecord {
    fn validate(&self) -> WireResult<()> {
        if self.flags != 0 {
            return Err(WireError::UnknownFlags {
                field: "dispatch control",
                flags: u64::from(self.flags),
                known: 0,
            });
        }
        validate_offset_pair(
            self.entries_offset,
            self.entry_count,
            "DispatchControlRecord.entries",
        )?;
        ensure_limit(LimitKind::PhaseEntries, self.entry_count as usize)?;
        validate_nonzero(
            self.dispatch_serial,
            "DispatchControlRecord.dispatch_serial",
        )?;

        let context_control = self.control == ScriptDispatchControl::EntityDestroyed;
        let empty_control = context_control
            || matches!(
                self.control,
                ScriptDispatchControl::BeginFrame
                    | ScriptDispatchControl::EndFrame
                    | ScriptDispatchControl::PumpEvents
            );
        if empty_control && self.entry_count != 0 {
            return Err(WireError::InvalidSemantics(
                "frame and event-pump controls require an empty entry list",
            ));
        }
        if !empty_control && self.entry_count == 0 {
            return Err(WireError::InvalidSemantics(
                "lifecycle and retirement controls require entries",
            ));
        }
        if self.control == ScriptDispatchControl::RetireReferences || context_control {
            validate_nonzero(
                self.context_entity_bits,
                "DispatchControlRecord.context_entity_bits",
            )?;
        } else if self.context_entity_bits != 0 {
            return Err(WireError::NonZeroReserved {
                field: "DispatchControlRecord.context_entity_bits",
            });
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DispatchLifecycleEntry {
    pub gc_handle: u64,
    pub entity_bits: u64,
    pub script_type_id: u64,
}

impl WireRecord for DispatchLifecycleEntry {
    const SIZE: usize = 24;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            gc_handle: read_u64(bytes, 0)?,
            entity_bits: read_u64(bytes, 8)?,
            script_type_id: read_u64(bytes, 16)?,
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u64(bytes, 0, self.gc_handle)?;
        write_u64(bytes, 8, self.entity_bits)?;
        write_u64(bytes, 16, self.script_type_id)?;
        Ok(())
    }
}

impl DispatchLifecycleEntry {
    fn validate(&self) -> WireResult<()> {
        validate_nonzero(self.gc_handle, "DispatchLifecycleEntry.gc_handle")?;
        validate_nonzero(self.entity_bits, "DispatchLifecycleEntry.entity_bits")?;
        validate_nonzero(self.script_type_id, "DispatchLifecycleEntry.script_type_id")?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DispatchAttachmentEntry {
    pub gc_handle: u64,
    pub entity_bits: u64,
    pub script_type_id: u64,
    pub attachment_identity: u64,
    pub enabled: u8,
}

impl WireRecord for DispatchAttachmentEntry {
    const SIZE: usize = 40;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            gc_handle: read_u64(bytes, 0)?,
            entity_bits: read_u64(bytes, 8)?,
            script_type_id: read_u64(bytes, 16)?,
            attachment_identity: read_u64(bytes, 24)?,
            enabled: bytes[32],
        };
        validate_zero(bytes, 33, 7, "DispatchAttachmentEntry.reserved")?;
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u64(bytes, 0, self.gc_handle)?;
        write_u64(bytes, 8, self.entity_bits)?;
        write_u64(bytes, 16, self.script_type_id)?;
        write_u64(bytes, 24, self.attachment_identity)?;
        bytes[32] = self.enabled;
        Ok(())
    }
}

impl DispatchAttachmentEntry {
    fn validate(&self) -> WireResult<()> {
        validate_nonzero(self.gc_handle, "DispatchAttachmentEntry.gc_handle")?;
        validate_nonzero(self.entity_bits, "DispatchAttachmentEntry.entity_bits")?;
        validate_nonzero(
            self.script_type_id,
            "DispatchAttachmentEntry.script_type_id",
        )?;
        validate_nonzero(
            self.attachment_identity,
            "DispatchAttachmentEntry.attachment_identity",
        )?;
        if self.enabled > 1 {
            return Err(WireError::InvalidSemantics(
                "DispatchAttachmentEntry.enabled",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DispatchCollisionEntry {
    pub gc_handle: u64,
    pub entity_bits: u64,
    pub other_entity_bits: u64,
    pub contacts_offset: u32,
    pub contacts_count: u32,
    pub impulse0: f32,
    pub impulse1: f32,
    pub kind: u8,
}

impl WireRecord for DispatchCollisionEntry {
    const SIZE: usize = 48;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        validate_zero(bytes, 41, 7, "DispatchCollisionEntry.reserved")?;
        let result = Self {
            gc_handle: read_u64(bytes, 0)?,
            entity_bits: read_u64(bytes, 8)?,
            other_entity_bits: read_u64(bytes, 16)?,
            contacts_offset: read_u32(bytes, 24)?,
            contacts_count: read_u32(bytes, 28)?,
            impulse0: f32::from_bits(read_u32(bytes, 32)?),
            impulse1: f32::from_bits(read_u32(bytes, 36)?),
            kind: bytes[40],
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u64(bytes, 0, self.gc_handle)?;
        write_u64(bytes, 8, self.entity_bits)?;
        write_u64(bytes, 16, self.other_entity_bits)?;
        write_u32(bytes, 24, self.contacts_offset)?;
        write_u32(bytes, 28, self.contacts_count)?;
        write_u32(bytes, 32, self.impulse0.to_bits())?;
        write_u32(bytes, 36, self.impulse1.to_bits())?;
        bytes[40] = self.kind;
        Ok(())
    }
}

impl DispatchCollisionEntry {
    fn validate(&self) -> WireResult<()> {
        validate_nonzero(self.gc_handle, "DispatchCollisionEntry.gc_handle")?;
        validate_nonzero(self.entity_bits, "DispatchCollisionEntry.entity_bits")?;
        validate_nonzero(
            self.other_entity_bits,
            "DispatchCollisionEntry.other_entity_bits",
        )?;
        validate_offset_pair(
            self.contacts_offset,
            self.contacts_count,
            "DispatchCollisionEntry.contacts",
        )?;
        ensure_limit(LimitKind::CollectionElements, self.contacts_count as usize)?;
        validate_finite(self.impulse0, "dispatch collision impulse0 must be finite")?;
        validate_finite(self.impulse1, "dispatch collision impulse1 must be finite")?;
        validate_event_kind(self.kind, "dispatch collision kind")?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DispatchTriggerEntry {
    pub gc_handle: u64,
    pub entity_bits: u64,
    pub other_entity_bits: u64,
    pub kind: u8,
}

impl WireRecord for DispatchTriggerEntry {
    const SIZE: usize = 32;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        validate_zero(bytes, 25, 7, "DispatchTriggerEntry.reserved")?;
        let result = Self {
            gc_handle: read_u64(bytes, 0)?,
            entity_bits: read_u64(bytes, 8)?,
            other_entity_bits: read_u64(bytes, 16)?,
            kind: bytes[24],
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u64(bytes, 0, self.gc_handle)?;
        write_u64(bytes, 8, self.entity_bits)?;
        write_u64(bytes, 16, self.other_entity_bits)?;
        bytes[24] = self.kind;
        Ok(())
    }
}

impl DispatchTriggerEntry {
    fn validate(&self) -> WireResult<()> {
        validate_nonzero(self.gc_handle, "DispatchTriggerEntry.gc_handle")?;
        validate_nonzero(self.entity_bits, "DispatchTriggerEntry.entity_bits")?;
        validate_nonzero(
            self.other_entity_bits,
            "DispatchTriggerEntry.other_entity_bits",
        )?;
        validate_event_kind(self.kind, "dispatch trigger kind")?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DispatchContactPoint3D {
    pub position_x: f32,
    pub position_y: f32,
    pub position_z: f32,
    pub normal_x: f32,
    pub normal_y: f32,
    pub normal_z: f32,
    pub penetration: f32,
    pub impulse: f32,
}

impl WireRecord for DispatchContactPoint3D {
    const SIZE: usize = 32;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            position_x: f32::from_bits(read_u32(bytes, 0)?),
            position_y: f32::from_bits(read_u32(bytes, 4)?),
            position_z: f32::from_bits(read_u32(bytes, 8)?),
            normal_x: f32::from_bits(read_u32(bytes, 12)?),
            normal_y: f32::from_bits(read_u32(bytes, 16)?),
            normal_z: f32::from_bits(read_u32(bytes, 20)?),
            penetration: f32::from_bits(read_u32(bytes, 24)?),
            impulse: f32::from_bits(read_u32(bytes, 28)?),
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u32(bytes, 0, self.position_x.to_bits())?;
        write_u32(bytes, 4, self.position_y.to_bits())?;
        write_u32(bytes, 8, self.position_z.to_bits())?;
        write_u32(bytes, 12, self.normal_x.to_bits())?;
        write_u32(bytes, 16, self.normal_y.to_bits())?;
        write_u32(bytes, 20, self.normal_z.to_bits())?;
        write_u32(bytes, 24, self.penetration.to_bits())?;
        write_u32(bytes, 28, self.impulse.to_bits())?;
        Ok(())
    }
}

impl DispatchContactPoint3D {
    fn validate(&self) -> WireResult<()> {
        for (value, field) in [
            (self.position_x, "3D contact position_x must be finite"),
            (self.position_y, "3D contact position_y must be finite"),
            (self.position_z, "3D contact position_z must be finite"),
            (self.normal_x, "3D contact normal_x must be finite"),
            (self.normal_y, "3D contact normal_y must be finite"),
            (self.normal_z, "3D contact normal_z must be finite"),
            (self.penetration, "3D contact penetration must be finite"),
            (self.impulse, "3D contact impulse must be finite"),
        ] {
            validate_finite(value, field)?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DispatchContactPoint2D {
    pub position_x: f32,
    pub position_y: f32,
    pub normal_x: f32,
    pub normal_y: f32,
    pub penetration: f32,
    pub impulse: f32,
}

impl WireRecord for DispatchContactPoint2D {
    const SIZE: usize = 24;

    fn decode(bytes: &[u8]) -> WireResult<Self> {
        let bytes = record_input(bytes, Self::SIZE)?;
        let result = Self {
            position_x: f32::from_bits(read_u32(bytes, 0)?),
            position_y: f32::from_bits(read_u32(bytes, 4)?),
            normal_x: f32::from_bits(read_u32(bytes, 8)?),
            normal_y: f32::from_bits(read_u32(bytes, 12)?),
            penetration: f32::from_bits(read_u32(bytes, 16)?),
            impulse: f32::from_bits(read_u32(bytes, 20)?),
        };
        result.validate()?;
        Ok(result)
    }

    fn encode(&self, bytes: &mut [u8]) -> WireResult<()> {
        self.validate()?;
        let bytes = record_output(bytes, Self::SIZE)?;
        write_u32(bytes, 0, self.position_x.to_bits())?;
        write_u32(bytes, 4, self.position_y.to_bits())?;
        write_u32(bytes, 8, self.normal_x.to_bits())?;
        write_u32(bytes, 12, self.normal_y.to_bits())?;
        write_u32(bytes, 16, self.penetration.to_bits())?;
        write_u32(bytes, 20, self.impulse.to_bits())?;
        Ok(())
    }
}

impl DispatchContactPoint2D {
    fn validate(&self) -> WireResult<()> {
        for (value, field) in [
            (self.position_x, "2D contact position_x must be finite"),
            (self.position_y, "2D contact position_y must be finite"),
            (self.normal_x, "2D contact normal_x must be finite"),
            (self.normal_y, "2D contact normal_y must be finite"),
            (self.penetration, "2D contact penetration must be finite"),
            (self.impulse, "2D contact impulse must be finite"),
        ] {
            validate_finite(value, field)?;
        }
        Ok(())
    }
}

fn validate_event_kind(kind: u8, field: &'static str) -> WireResult<()> {
    if kind > 2 {
        return Err(WireError::InvalidEnum {
            field,
            value: u64::from(kind),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn script_owner() -> OwnerKey {
        OwnerKey::script(
            0x0102_0304_0506_0708,
            0x1112_1314_1516_1718,
            0x2122_2324_2526_2728,
            0x3132_3334_3536_3738,
        )
        .unwrap()
    }

    fn reference_owner() -> OwnerKey {
        OwnerKey::reference(
            0x0102_0304_0506_0708,
            0x1112_1314_1516_1718,
            0x2122_2324_2526_2728,
            0x3132_3334_3536_3738,
            0x4142_4344_4546_4748,
        )
        .unwrap()
    }

    fn digest(seed: u64) -> Digest128 {
        Digest128 {
            low: seed,
            high: seed + 1,
        }
    }

    fn round_trip<R>(record: R)
    where
        R: WireRecord + fmt::Debug + PartialEq,
    {
        let mut bytes = vec![0xaa; R::SIZE];
        record.encode(&mut bytes).unwrap();
        let encoded = bytes
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        let record_name = std::any::type_name::<R>().rsplit("::").next().unwrap();
        let expected = match record_name {
            "OwnerKey" => "000000000000000008070605040302011817161514131211282726252423222138373635343332310000000000000000",
            "FetchQuery" => "00000000000000000807060504030201181716151413121128272625242322213837363534333231000000000000000000000000000000008000000003000500",
            "OwnerSnapshot" => "00000000000000000807060504030201181716151413121128272625242322213837363534333231000000000000000003000000000000000400000000000000050000000000000080000000100000009000000002000000c0000000010000000001000004000000",
            "DynamicFieldRecord" => "070000000300020008000000000000004001000009000000",
            "ResolvedReferenceRecord" => "09000000070000000c000000020006000a000000000000000b000000000000000c000000000000000d000000000000000e000000000000009001000004000000",
            "PatchOwnerRecord" => "0000000000000000080706050403020118171615141312112827262524232221383736353433323100000000000000000f000000000000008000000002000000",
            "NonReferencePatch" => "0300000000000000100000000000000000010000080000000000000000000000",
            "PatchResult" => "03000000000000001100000000000000",
            "OwnerRevisionRecord" => "0000000000000000080706050403020118171615141312112827262524232221383736353433323100000000000000001200000000000000130000000000000014000000000000009000000002000000",
            "InstallHandleRecord" => "01000000000000000807060504030201181716151413121128272625242322213837363534333231484746454443424115000000000000001600000000000000",
            "InstallHandleResult" => "160000000000000017000000000000000100000000000000",
            "PrepareSourceRecord" => "000000000000000008070605040302011817161514131211282726252423222138373635343332310000000000000000180000000000000019000000000000001a00000000000000a000000002000000e0000000010000000801000002000000",
            "MutationPatch" => "04000000010000001b0000000000000040010000080000000000000000000000",
            "AdoptionNode" => "01000000000000001c000000000000001d0000000000000090010000100000000200000000000000",
            "AdoptionField" => "0100000005000000a0010000070000000000000000000000",
            "PrepareReceipt" => "1e000000000000001f000000000000000004000001000000020000000500000020000000000000002100000000000000",
            "PreparedPlanHeader" => "2200000000000000230000000000000060000000010000008800000002000000",
            "AdoptionIdentity" => "01000000000000002300000000000000240000000000000025000000000000002600000000000000",
            "RetirementIdentity" => "23000000000000002700000000000000280000000000000029000000000000002a000000000000000100000000000000",
            "CommitBody" => "2b000000000000002c000000000000002d000000000000002e0000000000000070000000010000000200000000000000",
            "CommitHandleRecord" => "01000000000000002f000000000000002300000000000000240000000000000025000000000000002600000000000000",
            "CommitReceipt" => "300000000000000031000000000000003200000000000000230000000000000001000000020000003300000000000000",
            "DispatchPhaseRecord" => "0100000000000000600000000100000033000000000000000000803e00000000",
            "DispatchPhaseEntry" => "3400000000000000350000000000000036000000000000000300000000000000",
            "DispatchControlRecord" => "0200000000000000600000000100000037000000000000000000000000000000",
            "DispatchLifecycleEntry" => "380000000000000039000000000000003a00000000000000",
            "DispatchAttachmentEntry" => "380000000000000039000000000000003a000000000000003b000000000000000100000000000000",
            _ => panic!("missing golden vector for {record_name}"),
        };
        assert_eq!(encoded, expected, "golden vector changed for {record_name}");
        assert_eq!(R::decode(&bytes).unwrap(), record);
    }

    fn abi4_round_trip<R>(record: R)
    where
        R: WireRecord + fmt::Debug + PartialEq,
    {
        let mut bytes = vec![0xaa; R::SIZE];
        record.encode(&mut bytes).unwrap();
        assert_eq!(R::decode(&bytes).unwrap(), record);
    }

    #[test]
    fn header_has_the_frozen_little_endian_golden_vector() {
        let header = PacketHeader {
            opcode: Opcode::Commit,
            flags: PACKET_FLAG_RESPONSE | PACKET_FLAG_RESET_CACHES,
            status: PacketStatus::Ok,
            used_bytes: 128,
            required_bytes: 128,
            record_count: 1,
            records_offset: 64,
            payload_offset: 112,
            payload_length: 16,
            request_id: 0x0102_0304_0506_0708,
            transaction_id: 0x1112_1314_1516_1718,
            storage_epoch: 0x2122_2324_2526_2728,
        };
        let expected = [
            0x41, 0x43, 0x53, 0x50, 0x02, 0x00, 0x40, 0x00, 0x12, 0x00, 0x03, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x80, 0x00, 0x00, 0x00, 0x80, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00,
            0x40, 0x00, 0x00, 0x00, 0x70, 0x00, 0x00, 0x00, 0x10, 0x00, 0x00, 0x00, 0x08, 0x07,
            0x06, 0x05, 0x04, 0x03, 0x02, 0x01, 0x18, 0x17, 0x16, 0x15, 0x14, 0x13, 0x12, 0x11,
            0x28, 0x27, 0x26, 0x25, 0x24, 0x23, 0x22, 0x21,
        ];
        let mut packet = [0; 128];
        header.encode(&mut packet).unwrap();
        assert_eq!(&packet[..PACKET_HEADER_BYTES], &expected);
        assert_eq!(PacketHeader::decode(&packet).unwrap(), header);
    }

    #[test]
    fn owner_key_has_the_frozen_little_endian_golden_vector() {
        let owner = reference_owner();
        let expected = [
            0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x08, 0x07, 0x06, 0x05, 0x04, 0x03,
            0x02, 0x01, 0x18, 0x17, 0x16, 0x15, 0x14, 0x13, 0x12, 0x11, 0x28, 0x27, 0x26, 0x25,
            0x24, 0x23, 0x22, 0x21, 0x38, 0x37, 0x36, 0x35, 0x34, 0x33, 0x32, 0x31, 0x48, 0x47,
            0x46, 0x45, 0x44, 0x43, 0x42, 0x41,
        ];
        let mut bytes = [0; OwnerKey::SIZE];
        owner.encode(&mut bytes).unwrap();
        assert_eq!(bytes, expected);
        assert_eq!(OwnerKey::decode(&expected).unwrap(), owner);
    }

    #[test]
    fn script_owner_requires_a_nonzero_attachment_identity() {
        assert!(matches!(
            OwnerKey::script(1, 2, 3, 0),
            Err(WireError::InvalidOwnerKey(
                "script owner attachment identity is zero"
            ))
        ));

        let mut bytes = [0; OwnerKey::SIZE];
        write_u32(&mut bytes, 0, OwnerKind::Script.into()).unwrap();
        write_u64(&mut bytes, 8, 1).unwrap();
        write_u64(&mut bytes, 16, 2).unwrap();
        write_u64(&mut bytes, 24, 3).unwrap();
        assert!(matches!(
            OwnerKey::decode(&bytes),
            Err(WireError::InvalidOwnerKey(
                "script owner attachment identity is zero"
            ))
        ));
    }

    #[test]
    fn adoption_node_has_the_frozen_packed_golden_vector() {
        let node = AdoptionNode {
            local_reference_id: 0x0102_0304,
            dynamic_start: 0x1122_3344,
            concrete_type_id: 0x1112_1314_1516_1718,
            expected_layout_id: 0x2122_2324_2526_2728,
            fixed_offset: 0x0102_0308,
            fixed_length: 0x0000_0100,
            dynamic_count: 0x1234,
        };
        let expected = [
            0x04, 0x03, 0x02, 0x01, 0x44, 0x33, 0x22, 0x11, 0x18, 0x17, 0x16, 0x15, 0x14, 0x13,
            0x12, 0x11, 0x28, 0x27, 0x26, 0x25, 0x24, 0x23, 0x22, 0x21, 0x08, 0x03, 0x02, 0x01,
            0x00, 0x01, 0x00, 0x00, 0x34, 0x12, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ];
        let mut bytes = [0; AdoptionNode::SIZE];
        node.encode(&mut bytes).unwrap();
        assert_eq!(bytes, expected);
        assert_eq!(AdoptionNode::decode(&bytes).unwrap(), node);
    }

    #[test]
    fn every_frozen_record_round_trips_at_its_exact_size() {
        let script = script_owner();
        let reference = reference_owner();

        round_trip(script);
        round_trip(FetchQuery {
            owner: script,
            known_owner_revision: 0,
            field_ids_offset: 128,
            field_count: 3,
            flags: FETCH_FLAG_FIXED_BLOB | FETCH_FLAG_RESOLVE_REFERENCES,
        });
        round_trip(OwnerSnapshot {
            owner: script,
            owner_revision: 3,
            fixed_revision: 4,
            graph_revision: 5,
            fixed_offset: 128,
            fixed_length: 16,
            dynamic_records_offset: 144,
            dynamic_record_count: 2,
            resolved_references_offset: 192,
            resolved_reference_count: 1,
            canonical_name_offset: 256,
            canonical_name_length: 4,
        });
        round_trip(DynamicFieldRecord {
            field_id: 7,
            encoding: DynamicEncoding::List,
            flags: DYNAMIC_FIELD_FLAG_CONTAINS_REFERENCES,
            field_revision: 8,
            data_offset: 320,
            data_length: 9,
        });
        round_trip(ResolvedReferenceRecord {
            occurrence_id: 9,
            field_id: 7,
            wire_offset: 12,
            role: ReferenceRole::DynamicValue,
            flags: RESOLVED_REFERENCE_FLAG_HANDLE_PRESENT | RESOLVED_REFERENCE_FLAG_NAME_PRESENT,
            reference_id: 10,
            table_owner_id: 11,
            concrete_type_id: 12,
            layout_id: 13,
            gc_handle: 14,
            canonical_name_offset: 400,
            canonical_name_length: 4,
        });
        round_trip(PatchOwnerRecord {
            owner: script,
            expected_owner_revision: 15,
            patches_offset: 128,
            patch_count: 2,
        });
        round_trip(NonReferencePatch {
            field_id: 3,
            flags: 0,
            expected_field_revision: 16,
            value_offset: 256,
            value_length: 8,
        });
        round_trip(PatchResult {
            field_id: 3,
            field_revision: 17,
        });
        round_trip(OwnerRevisionRecord {
            owner: script,
            owner_revision: 18,
            fixed_revision: 19,
            graph_revision: 20,
            patch_results_offset: 144,
            patch_result_count: 2,
        });
        round_trip(InstallHandleRecord {
            owner: reference,
            expected_graph_revision: 21,
            candidate_gc_handle: 22,
        });
        round_trip(InstallHandleResult {
            winner_gc_handle: 22,
            graph_revision: 23,
            flags: INSTALL_HANDLE_RESULT_FLAG_INSTALLED_CANDIDATE,
        });
        round_trip(PrepareSourceRecord {
            owner: script,
            expected_owner_revision: 24,
            expected_graph_revision: 25,
            external_table_owner_id: 26,
            patches_offset: 160,
            patch_count: 2,
            nodes_offset: 224,
            node_count: 1,
            node_fields_offset: 264,
            node_field_count: 2,
        });
        round_trip(MutationPatch {
            field_id: 4,
            flags: PATCH_FLAG_DETACHED_REFERENCE_IDS,
            expected_field_revision: 27,
            replacement_offset: 320,
            replacement_length: 8,
        });
        round_trip(AdoptionNode {
            local_reference_id: 1,
            dynamic_start: 0,
            concrete_type_id: 28,
            expected_layout_id: 29,
            fixed_offset: 400,
            fixed_length: 16,
            dynamic_count: 2,
        });
        round_trip(AdoptionField {
            local_reference_id: 1,
            field_id: 5,
            data_offset: 416,
            data_length: 7,
            flags: 0,
        });
        round_trip(PrepareReceipt {
            plan_digest: digest(30),
            fetch_prepared_required_bytes: 1024,
            adoption_count: 1,
            retirement_count: 2,
            flags: PREPARE_RECEIPT_FLAG_CREATED_TABLE | PREPARE_RECEIPT_FLAG_HAS_RETIREMENTS,
            expiry_dispatch_serial: 32,
            predicted_owner_revision: 33,
        });
        round_trip(PreparedPlanHeader {
            plan_digest: digest(34),
            adoption_count: 1,
            retirement_count: 2,
            adoptions_offset: 96,
            retirements_offset: 136,
        });
        round_trip(AdoptionIdentity {
            local_reference_id: 1,
            table_owner_id: 35,
            final_reference_id: 36,
            concrete_type_id: 37,
            layout_id: 38,
        });
        round_trip(RetirementIdentity {
            table_owner_id: 35,
            reference_id: 39,
            concrete_type_id: 40,
            layout_id: 41,
            gc_handle: 42,
            reason: 1,
        });
        round_trip(CommitBody {
            plan_digest: digest(43),
            retirement_ack_digest: digest(45),
            handles_offset: 112,
            handle_count: 1,
            validated_retirement_count: 2,
            flags: 0,
        });
        round_trip(CommitHandleRecord {
            local_reference_id: 1,
            flags: 0,
            gc_handle: 47,
            table_owner_id: 35,
            final_reference_id: 36,
            concrete_type_id: 37,
            layout_id: 38,
        });
        round_trip(CommitReceipt {
            owner_revision: 48,
            fixed_revision: 49,
            graph_revision: 50,
            table_owner_id: 35,
            adopted_count: 1,
            retired_count: 2,
            terminal_digest: 51,
        });
        round_trip(DispatchPhaseRecord {
            phase: ScriptDispatchPhase::FixedUpdate,
            flags: 0,
            entries_offset: 96,
            entry_count: 1,
            dispatch_serial: 51,
            delta_seconds: 0.25,
        });
        round_trip(DispatchPhaseEntry {
            gc_handle: 52,
            entity_bits: 53,
            script_type_id: 54,
            flags: PHASE_ENTRY_FLAG_START | PHASE_ENTRY_FLAG_INVOKE,
        });
        round_trip(DispatchControlRecord {
            control: ScriptDispatchControl::Awake,
            flags: 0,
            entries_offset: 96,
            entry_count: 1,
            dispatch_serial: 55,
            context_entity_bits: 0,
        });
        round_trip(DispatchLifecycleEntry {
            gc_handle: 56,
            entity_bits: 57,
            script_type_id: 58,
        });
        round_trip(DispatchAttachmentEntry {
            gc_handle: 56,
            entity_bits: 57,
            script_type_id: 58,
            attachment_identity: 59,
            enabled: 1,
        });

        assert_eq!(FetchQuery::SIZE, 64);
        assert_eq!(OwnerSnapshot::SIZE, 104);
        assert_eq!(DynamicFieldRecord::SIZE, 24);
        assert_eq!(ResolvedReferenceRecord::SIZE, 64);
        assert_eq!(PatchOwnerRecord::SIZE, 64);
        assert_eq!(NonReferencePatch::SIZE, 32);
        assert_eq!(OwnerRevisionRecord::SIZE, 80);
        assert_eq!(PatchResult::SIZE, 16);
        assert_eq!(InstallHandleRecord::SIZE, 64);
        assert_eq!(InstallHandleResult::SIZE, 24);
        assert_eq!(PrepareSourceRecord::SIZE, 96);
        assert_eq!(MutationPatch::SIZE, 32);
        assert_eq!(AdoptionNode::SIZE, 40);
        assert_eq!(AdoptionField::SIZE, 24);
        assert_eq!(PrepareReceipt::SIZE, 48);
        assert_eq!(PreparedPlanHeader::SIZE, 32);
        assert_eq!(AdoptionIdentity::SIZE, 40);
        assert_eq!(RetirementIdentity::SIZE, 48);
        assert_eq!(CommitBody::SIZE, 48);
        assert_eq!(CommitHandleRecord::SIZE, 48);
        assert_eq!(CommitReceipt::SIZE, 48);
        assert_eq!(DispatchPhaseRecord::SIZE, 32);
        assert_eq!(DispatchPhaseEntry::SIZE, 32);
        assert_eq!(DispatchControlRecord::SIZE, 32);
        assert_eq!(DispatchLifecycleEntry::SIZE, 24);
        assert_eq!(DispatchAttachmentEntry::SIZE, 40);
    }

    #[test]
    fn attachment_entry_rejects_noncanonical_enabled_and_reserved_padding() {
        let entry = DispatchAttachmentEntry {
            gc_handle: 1,
            entity_bits: 2,
            script_type_id: 3,
            attachment_identity: 4,
            enabled: 1,
        };
        let mut bytes = [0; DispatchAttachmentEntry::SIZE];
        entry.encode(&mut bytes).unwrap();

        bytes[32] = 2;
        assert_eq!(
            DispatchAttachmentEntry::decode(&bytes),
            Err(WireError::InvalidSemantics(
                "DispatchAttachmentEntry.enabled"
            ))
        );

        bytes[32] = 1;
        bytes[39] = 1;
        assert_eq!(
            DispatchAttachmentEntry::decode(&bytes),
            Err(WireError::NonZeroReserved {
                field: "DispatchAttachmentEntry.reserved"
            })
        );
    }

    #[test]
    fn all_status_opcode_encoding_and_flag_values_are_frozen() {
        for (raw, status) in [
            PacketStatus::Ok,
            PacketStatus::InvalidPacket,
            PacketStatus::AbiMismatch,
            PacketStatus::BufferTooSmall,
            PacketStatus::LimitExceeded,
            PacketStatus::NotFound,
            PacketStatus::IdentityMismatch,
            PacketStatus::RevisionConflict,
            PacketStatus::TransactionNotFound,
            PacketStatus::TransactionState,
            PacketStatus::HandleRejected,
            PacketStatus::AccessViolation,
            PacketStatus::Internal,
            PacketStatus::FatalManaged,
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(u32::from(status), raw as u32);
            assert_eq!(PacketStatus::try_from(raw as u32).unwrap(), status);
        }
        assert_eq!(u16::from(Opcode::Fetch), 0x0001);
        assert_eq!(u16::from(Opcode::PatchNonReference), 0x0002);
        assert_eq!(u16::from(Opcode::InstallHandles), 0x0003);
        assert_eq!(u16::from(Opcode::Prepare), 0x0010);
        assert_eq!(u16::from(Opcode::FetchPrepared), 0x0011);
        assert_eq!(u16::from(Opcode::Commit), 0x0012);
        assert_eq!(u16::from(Opcode::Abort), 0x0013);
        assert_eq!(u16::from(Opcode::DispatchPhase), 0x8001);
        assert_eq!(u16::from(Opcode::DispatchControl), 0x8002);
        assert_eq!(u16::from(ScriptDispatchControl::BeginFrame), 0);
        assert_eq!(u16::from(ScriptDispatchControl::EndFrame), 1);
        assert_eq!(u16::from(ScriptDispatchControl::Awake), 2);
        assert_eq!(u16::from(ScriptDispatchControl::Enable), 3);
        assert_eq!(u16::from(ScriptDispatchControl::Disable), 4);
        assert_eq!(u16::from(ScriptDispatchControl::Destroy), 5);
        assert_eq!(u16::from(ScriptDispatchControl::RetireReferences), 6);
        assert_eq!(u16::from(ScriptDispatchControl::PumpEvents), 7);
        assert_eq!(u16::from(ScriptDispatchControl::Collision3D), 8);
        assert_eq!(u16::from(ScriptDispatchControl::Trigger3D), 9);
        assert_eq!(u16::from(ScriptDispatchControl::Collision2D), 10);
        assert_eq!(u16::from(ScriptDispatchControl::Trigger2D), 11);
        assert_eq!(u16::from(ScriptDispatchControl::EntityDestroyed), 12);
        assert_eq!(u16::from(ScriptDispatchControl::BindAttachment), 13);
        assert_eq!(PACKET_KNOWN_FLAGS, 0x000f);
    }

    #[test]
    fn abi4_physics_records_round_trip_at_locked_sizes() {
        abi4_round_trip(DispatchCollisionEntry {
            gc_handle: 1,
            entity_bits: 2,
            other_entity_bits: 3,
            contacts_offset: 112,
            contacts_count: 2,
            impulse0: 4.0,
            impulse1: 5.0,
            kind: 1,
        });
        abi4_round_trip(DispatchTriggerEntry {
            gc_handle: 6,
            entity_bits: 7,
            other_entity_bits: 8,
            kind: 2,
        });
        abi4_round_trip(DispatchContactPoint3D {
            position_x: 1.0,
            position_y: 2.0,
            position_z: 3.0,
            normal_x: 4.0,
            normal_y: 5.0,
            normal_z: 6.0,
            penetration: 7.0,
            impulse: 8.0,
        });
        abi4_round_trip(DispatchContactPoint2D {
            position_x: 1.0,
            position_y: 2.0,
            normal_x: 3.0,
            normal_y: 4.0,
            penetration: 5.0,
            impulse: 6.0,
        });
        assert_eq!(DispatchCollisionEntry::SIZE, 48);
        assert_eq!(DispatchTriggerEntry::SIZE, 32);
        assert_eq!(DispatchContactPoint3D::SIZE, 32);
        assert_eq!(DispatchContactPoint2D::SIZE, 24);
    }

    #[test]
    fn builder_produces_canonical_ranges_and_clears_stale_bytes() {
        let dynamic = DynamicFieldRecord {
            field_id: 1,
            encoding: DynamicEncoding::Scalar,
            flags: 0,
            field_revision: 1,
            data_offset: 88,
            data_length: 3,
        };
        let mut packet = [0xaa; 128];
        let mut builder = PacketBuilder::new(&mut packet, Opcode::Fetch, 7).unwrap();
        let records = builder
            .append_records(&[dynamic], "dynamic records")
            .unwrap();
        let payload = builder.append_bytes(b"abc", "payload").unwrap();
        builder.set_top_level_records(records, 1).unwrap();
        builder.set_byte_payload(payload);
        let used = builder.finish().unwrap();
        assert_eq!(used, 91);
        assert!(packet[used..].iter().all(|byte| *byte == 0));

        let view = PacketView::decode_request_with_records::<DynamicFieldRecord>(&packet).unwrap();
        assert_eq!(
            view.records::<DynamicFieldRecord>(64, 1, "dynamic records")
                .unwrap(),
            vec![dynamic]
        );
        assert_eq!(view.byte_range(88, 3, "payload").unwrap(), b"abc");
    }

    #[test]
    fn canonical_validation_rejects_overlap_gaps_padding_and_trailing_bytes() {
        fn view_with_used(used: u32) -> Vec<u8> {
            let mut packet = vec![0; used as usize];
            let mut header = PacketHeader::request(Opcode::Fetch, 1);
            header.used_bytes = used;
            header.required_bytes = used;
            header.encode(&mut packet).unwrap();
            packet
        }

        let packet = view_with_used(80);
        let view = PacketView::decode(&packet).unwrap();
        let overlap = [
            WireRange::bytes(64, 16, "first").unwrap(),
            WireRange::bytes(72, 8, "second").unwrap(),
        ];
        assert!(matches!(
            view.validate_canonical_ranges(&overlap),
            Err(WireError::OverlappingRange { .. })
        ));

        let gap = [WireRange::bytes(72, 8, "gap").unwrap()];
        assert_eq!(
            view.validate_canonical_ranges(&gap),
            Err(WireError::NonCanonicalOffset {
                expected: 64,
                actual: 72,
            })
        );

        let mut packet = view_with_used(73);
        packet[65] = 1;
        let view = PacketView::decode(&packet).unwrap();
        let padded = [
            WireRange::bytes(64, 1, "first").unwrap(),
            WireRange::bytes(72, 1, "second").unwrap(),
        ];
        assert_eq!(
            view.validate_canonical_ranges(&padded),
            Err(WireError::NonZeroPadding { offset: 65 })
        );

        let packet = view_with_used(72);
        let view = PacketView::decode(&packet).unwrap();
        assert_eq!(
            view.validate_canonical_ranges(&[WireRange::bytes(64, 1, "only").unwrap()]),
            Err(WireError::TrailingBytes {
                expected_end: 65,
                used: 72,
            })
        );
    }

    #[test]
    fn malformed_headers_offsets_reserved_fields_and_utf8_are_rejected() {
        let mut valid = [0; PACKET_HEADER_BYTES];
        PacketHeader::request(Opcode::Fetch, 1)
            .encode(&mut valid)
            .unwrap();
        for length in 0..PACKET_HEADER_BYTES {
            assert!(matches!(
                PacketHeader::decode(&valid[..length]),
                Err(WireError::Truncated { .. })
            ));
        }

        let mut malformed = valid;
        malformed[0] ^= 1;
        assert!(matches!(
            PacketHeader::decode(&malformed),
            Err(WireError::InvalidMagic(_))
        ));

        let mut malformed = valid;
        write_u16(&mut malformed, 10, 0x8000).unwrap();
        assert!(matches!(
            PacketHeader::decode(&malformed),
            Err(WireError::UnknownFlags { .. })
        ));

        assert!(matches!(
            WireRange::bytes(65, 1, "unaligned"),
            Err(WireError::MisalignedOffset { .. })
        ));
        assert!(matches!(
            WireRange::bytes(64, 0, "bad pair"),
            Err(WireError::InvalidOffsetPair { .. })
        ));

        let mut owner = [0; OwnerKey::SIZE];
        reference_owner().encode(&mut owner).unwrap();
        owner[4] = 1;
        assert_eq!(
            OwnerKey::decode(&owner),
            Err(WireError::NonZeroReserved {
                field: "OwnerKey.reserved"
            })
        );

        let mut packet = vec![0; 72];
        let mut header = PacketHeader::request(Opcode::Fetch, 1);
        header.used_bytes = 72;
        header.required_bytes = 72;
        header.payload_offset = 64;
        header.payload_length = 1;
        header.encode(&mut packet).unwrap();
        packet[64] = 0xff;
        let view = PacketView::decode(&packet).unwrap();
        assert_eq!(view.utf8(64, 1, "text"), Err(WireError::InvalidUtf8));
    }

    #[test]
    fn strict_direction_validation_rejects_invalid_response_combinations() {
        let mut packet = [0; PACKET_HEADER_BYTES];
        let mut unchanged = PacketHeader::request(Opcode::Fetch, 1);
        unchanged.flags = PACKET_FLAG_RESPONSE | PACKET_FLAG_UNCHANGED;
        unchanged.required_bytes = PACKET_HEADER_BYTES as u32;
        unchanged.encode(&mut packet).unwrap();
        PacketView::decode_response(&packet).unwrap();

        let mut invalid = unchanged;
        invalid.opcode = Opcode::Commit;
        invalid.encode(&mut packet).unwrap();
        assert!(matches!(
            PacketView::decode_response(&packet),
            Err(WireError::InvalidSemantics(_))
        ));

        let mut too_small = PacketHeader::request(Opcode::Fetch, 2);
        too_small.flags = PACKET_FLAG_RESPONSE;
        too_small.status = PacketStatus::BufferTooSmall;
        too_small.required_bytes = 128;
        too_small.encode(&mut packet).unwrap();
        PacketView::decode_response(&packet).unwrap();

        too_small.required_bytes = 64;
        too_small.encode(&mut packet).unwrap();
        assert!(matches!(
            PacketView::decode_response(&packet),
            Err(WireError::InvalidSemantics(_))
        ));

        let mut fatal_packet = [0; 72];
        let fatal = PacketHeader {
            opcode: Opcode::DispatchPhase,
            flags: PACKET_FLAG_RESPONSE | PACKET_FLAG_FATAL,
            status: PacketStatus::FatalManaged,
            used_bytes: 68,
            required_bytes: 68,
            record_count: 0,
            records_offset: 0,
            payload_offset: 64,
            payload_length: 4,
            request_id: 3,
            transaction_id: 0,
            storage_epoch: 1,
        };
        fatal.encode(&mut fatal_packet).unwrap();
        fatal_packet[64..68].copy_from_slice(b"boom");
        PacketView::decode_response(&fatal_packet).unwrap();

        let mut conflict_packet = [0; 72];
        let conflict = PacketHeader {
            opcode: Opcode::Commit,
            flags: PACKET_FLAG_RESPONSE | PACKET_FLAG_FATAL,
            status: PacketStatus::RevisionConflict,
            used_bytes: 69,
            required_bytes: 69,
            record_count: 0,
            records_offset: 0,
            payload_offset: 64,
            payload_length: 5,
            request_id: 4,
            transaction_id: 1,
            storage_epoch: 1,
        };
        conflict.encode(&mut conflict_packet).unwrap();
        conflict_packet[64..69].copy_from_slice(b"stale");
        PacketView::decode_response(&conflict_packet).unwrap();

        let mut missing_fatal = conflict;
        missing_fatal.flags = PACKET_FLAG_RESPONSE;
        missing_fatal.encode(&mut conflict_packet).unwrap();
        assert!(matches!(
            PacketView::decode_response(&conflict_packet),
            Err(WireError::InvalidSemantics(_))
        ));
    }

    #[test]
    fn error_responses_require_a_canonical_nonempty_detail_body() {
        fn error_response(used: u32, payload_offset: u32, payload_length: u32) -> Vec<u8> {
            let mut packet = vec![0; used as usize];
            let header = PacketHeader {
                opcode: Opcode::Fetch,
                flags: PACKET_FLAG_RESPONSE,
                status: PacketStatus::LimitExceeded,
                used_bytes: used,
                required_bytes: used,
                record_count: 0,
                records_offset: 0,
                payload_offset,
                payload_length,
                request_id: 1,
                transaction_id: 0,
                storage_epoch: 0,
            };
            header.encode(&mut packet).unwrap();
            if payload_length != 0 {
                let start = payload_offset as usize;
                let end = start + payload_length as usize;
                packet[start..end].fill(b'x');
            }
            packet
        }

        PacketView::decode_response(&error_response(68, 64, 4)).unwrap();

        for packet in [
            error_response(64, 0, 0),
            error_response(72, 0, 0),
            error_response(76, 72, 4),
            error_response(72, 64, 4),
        ] {
            assert!(matches!(
                PacketView::decode_response(&packet),
                Err(WireError::InvalidSemantics(_))
            ));
        }
    }

    #[test]
    fn request_epoch_required_bytes_and_transaction_semantics_are_strict() {
        let mut packet = [0; PACKET_HEADER_BYTES];
        let request = PacketHeader::request(Opcode::Fetch, 1);
        request.encode(&mut packet).unwrap();
        PacketView::decode_request(&packet).unwrap();

        let mut invalid = request;
        invalid.required_bytes = PACKET_HEADER_BYTES as u32;
        invalid.encode(&mut packet).unwrap();
        assert!(PacketView::decode_request(&packet).is_err());

        invalid = request;
        invalid.storage_epoch = 1;
        invalid.encode(&mut packet).unwrap();
        assert!(PacketView::decode_request(&packet).is_err());

        let mut reverse = PacketHeader::request(Opcode::DispatchPhase, 2);
        reverse.storage_epoch = 1;
        reverse.encode(&mut packet).unwrap();
        PacketView::decode_request(&packet).unwrap();
        reverse.storage_epoch = 0;
        reverse.encode(&mut packet).unwrap();
        assert!(PacketView::decode_request(&packet).is_err());

        invalid = PacketHeader::request(Opcode::Commit, 3);
        invalid.encode(&mut packet).unwrap();
        assert!(PacketView::decode_request(&packet).is_err());
        invalid.transaction_id = 7;
        invalid.encode(&mut packet).unwrap();
        PacketView::decode_request(&packet).unwrap();

        invalid = PacketHeader::request(Opcode::Prepare, 4);
        invalid.transaction_id = 7;
        invalid.encode(&mut packet).unwrap();
        assert!(PacketView::decode_request(&packet).is_err());
    }

    #[test]
    fn dispatch_phase_and_control_semantics_are_strict() {
        let entry = DispatchPhaseEntry {
            gc_handle: 1,
            entity_bits: 2,
            script_type_id: 3,
            flags: PHASE_ENTRY_FLAG_START,
        };
        let update = DispatchPhaseRecord {
            phase: ScriptDispatchPhase::Update,
            flags: 0,
            entries_offset: 96,
            entry_count: 1,
            dispatch_serial: 1,
            delta_seconds: 0.0,
        };
        update.validate_entries(&[entry]).unwrap();

        let fixed = DispatchPhaseRecord {
            phase: ScriptDispatchPhase::FixedUpdate,
            ..update
        };
        assert!(fixed.validate_entries(&[entry]).is_err());

        let mut bytes = [0; DispatchPhaseRecord::SIZE];
        let invalid_delta = DispatchPhaseRecord {
            delta_seconds: f32::NAN,
            ..update
        };
        assert!(invalid_delta.encode(&mut bytes).is_err());

        let begin = DispatchControlRecord {
            control: ScriptDispatchControl::BeginFrame,
            flags: 0,
            entries_offset: 0,
            entry_count: 0,
            dispatch_serial: 2,
            context_entity_bits: 0,
        };
        begin.encode(&mut bytes).unwrap();

        let entity_destroyed = DispatchControlRecord {
            control: ScriptDispatchControl::EntityDestroyed,
            dispatch_serial: 3,
            context_entity_bits: 4,
            ..begin
        };
        entity_destroyed.encode(&mut bytes).unwrap();
        assert!(DispatchControlRecord {
            context_entity_bits: 0,
            ..entity_destroyed
        }
        .encode(&mut bytes)
        .is_err());

        let retire = DispatchControlRecord {
            control: ScriptDispatchControl::RetireReferences,
            flags: 0,
            entries_offset: 96,
            entry_count: 1,
            dispatch_serial: 4,
            context_entity_bits: 4,
        };
        retire.encode(&mut bytes).unwrap();
        assert!(DispatchControlRecord {
            context_entity_bits: 0,
            ..retire
        }
        .encode(&mut bytes)
        .is_err());
        assert!(DispatchControlRecord {
            entries_offset: 96,
            entry_count: 1,
            ..begin
        }
        .encode(&mut bytes)
        .is_err());
    }

    #[test]
    fn null_and_non_null_reference_contracts_are_strict() {
        let null = ResolvedReferenceRecord {
            occurrence_id: 1,
            field_id: 2,
            wire_offset: 0,
            role: ReferenceRole::Fixed,
            flags: RESOLVED_REFERENCE_FLAG_NULL,
            reference_id: 0,
            table_owner_id: 0,
            concrete_type_id: 0,
            layout_id: 0,
            gc_handle: 0,
            canonical_name_offset: 0,
            canonical_name_length: 0,
        };
        let mut null_bytes = [0; ResolvedReferenceRecord::SIZE];
        null.encode(&mut null_bytes).unwrap();
        assert_eq!(ResolvedReferenceRecord::decode(&null_bytes).unwrap(), null);

        let mut invalid = null;
        invalid.gc_handle = 1;
        let mut bytes = [0; ResolvedReferenceRecord::SIZE];
        assert!(invalid.encode(&mut bytes).is_err());

        let mut non_null = null;
        non_null.flags = RESOLVED_REFERENCE_FLAG_HANDLE_PRESENT;
        non_null.reference_id = 3;
        non_null.table_owner_id = 4;
        non_null.concrete_type_id = 5;
        non_null.layout_id = 6;
        non_null.gc_handle = 7;
        let mut non_null_bytes = [0; ResolvedReferenceRecord::SIZE];
        non_null.encode(&mut non_null_bytes).unwrap();
        assert_eq!(
            ResolvedReferenceRecord::decode(&non_null_bytes).unwrap(),
            non_null
        );

        non_null.flags = 0;
        assert!(non_null.encode(&mut bytes).is_err());
    }

    #[test]
    fn little_endian_primitive_round_trips_cover_many_values_and_offsets() {
        let mut state = 0x4d59_5df4_d0f3_3173_u64;
        let mut bytes = [0; 24];
        for index in 0..10_000 {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let offset = index % 9;
            write_u64(&mut bytes, offset, state).unwrap();
            assert_eq!(read_u64(&bytes, offset).unwrap(), state);
            assert_eq!(
                &bytes[offset..offset + 8],
                &state.to_le_bytes(),
                "iteration {index}"
            );
        }
    }

    #[test]
    fn copied_packet_does_not_borrow_from_or_depend_on_the_source_heap() {
        let owner = reference_owner();
        let mut source = vec![0; OwnerKey::SIZE];
        owner.encode(&mut source).unwrap();
        let copied = source.clone();
        source.fill(0xdd);
        assert_eq!(OwnerKey::decode(&copied).unwrap(), owner);
    }
}

use super::core::*;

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
        if version != PACKET_ABI_V1 {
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
        write_u16(header, 4, PACKET_ABI_V1)?;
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
    pub(super) offset: u32,
    pub(super) length: u32,
    pub(super) field: &'static str,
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

pub(super) fn validate_range(
    offset: u32,
    length: u32,
    used: u32,
    field: &'static str,
) -> WireResult<()> {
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

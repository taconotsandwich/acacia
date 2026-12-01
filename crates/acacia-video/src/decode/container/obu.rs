//! AV1 OBU header, LEB128 size, and packet framing helpers shared across backends and fixtures.

/// `obu_type` values from the AV1 specification, section 6.2.2.
const OBU_SEQUENCE_HEADER: u8 = 1;

/// Structural failure parsing one AV1 Open Bitstream Unit (OBU).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Av1ObuError {
    ForbiddenBit { offset: usize },
    ReservedBit { offset: usize },
    TruncatedExtension { offset: usize },
    ExtensionReservedBits { offset: usize },
    TruncatedSize { offset: usize },
    Leb128Overflow { offset: usize },
    SizeExceedsHost { offset: usize },
    PayloadExceedsPacket { offset: usize, payload_len: usize },
}

/// One parsed low-overhead AV1 OBU borrowing its payload slice from the packet.
#[derive(Clone, Copy, Debug)]
pub struct Av1Obu<'a> {
    pub kind: u8,
    pub temporal_id: u8,
    pub spatial_id: u8,
    pub has_size_field: bool,
    pub offset: usize,
    pub payload_offset: usize,
    pub payload: &'a [u8],
}

/// Whether a decoder handed only this packet could start decoding.
///
/// False for a malformed packet as well as for an ordinary inter frame: a
/// caller uses this to choose where to *start*, and starting somewhere the
/// bytes cannot be parsed is the case it exists to avoid.
pub(super) fn is_random_access_point(packet: &[u8]) -> bool {
    let mut rest = packet;
    while let Some((obu_type, remainder)) = next_obu(rest) {
        if obu_type == OBU_SEQUENCE_HEADER {
            return true;
        }
        rest = remainder;
    }
    false
}

/// Split one OBU off the front, returning its type and what follows.
pub(crate) fn next_obu(packet: &[u8]) -> Option<(u8, &[u8])> {
    let (&header, rest) = packet.split_first()?;
    // obu_forbidden_bit must be zero; anything else is not an OBU stream, and
    // continuing would report a type read out of unrelated bytes.
    if header & 0b1000_0000 != 0 {
        return None;
    }
    let obu_type = (header >> 3) & 0b1111;
    let has_extension = header & 0b0000_0100 != 0;
    let has_size = header & 0b0000_0010 != 0;

    let rest = if has_extension {
        rest.split_first().map(|(_, rest)| rest)?
    } else {
        rest
    };

    if !has_size {
        // The OBU runs to the end of the packet, so there is nothing after it.
        return Some((obu_type, &[]));
    }
    let (size, leb_bytes) = read_leb128(rest, 0).ok()?;
    let size = usize::try_from(size).ok()?;
    let rest = rest.get(leb_bytes + size..)?;
    Some((obu_type, rest))
}

/// Parse one complete AV1 OBU starting at `offset`, validating header, extension, and size bounds.
/// Returns the parsed OBU and the byte cursor immediately after it.
pub fn parse_obu(bytes: &[u8], offset: usize) -> Result<(Av1Obu<'_>, usize), Av1ObuError> {
    let header_offset = offset;
    let mut cursor = offset;
    let header = *bytes.get(cursor).ok_or(Av1ObuError::PayloadExceedsPacket {
        offset: header_offset,
        payload_len: 1,
    })?;
    cursor += 1;
    if header & 0x80 != 0 {
        return Err(Av1ObuError::ForbiddenBit { offset: header_offset });
    }
    if header & 0x01 != 0 {
        return Err(Av1ObuError::ReservedBit { offset: header_offset });
    }
    let kind = (header >> 3) & 0x0f;
    let extension_flag = header & 0x04 != 0;
    let has_size_field = header & 0x02 != 0;
    let (temporal_id, spatial_id) = if extension_flag {
        let extension = *bytes
            .get(cursor)
            .ok_or(Av1ObuError::TruncatedExtension { offset: cursor })?;
        let ext_offset = cursor;
        cursor += 1;
        if extension & 0x07 != 0 {
            return Err(Av1ObuError::ExtensionReservedBits { offset: ext_offset });
        }
        ((extension >> 5) & 0x07, (extension >> 3) & 0x03)
    } else {
        (0, 0)
    };
    if !has_size_field {
        return Ok((
            Av1Obu {
                kind,
                temporal_id,
                spatial_id,
                has_size_field: false,
                offset: header_offset,
                payload_offset: cursor,
                payload: &bytes[cursor..],
            },
            bytes.len(),
        ));
    }
    let (size, leb_bytes) = read_leb128(bytes, cursor)?;
    let payload_offset = cursor + leb_bytes;
    let payload_len = usize::try_from(size).map_err(|_| Av1ObuError::SizeExceedsHost {
        offset: payload_offset - 1,
    })?;
    let payload_end = payload_offset
        .checked_add(payload_len)
        .filter(|end| *end <= bytes.len())
        .ok_or(Av1ObuError::PayloadExceedsPacket {
            offset: header_offset,
            payload_len,
        })?;
    Ok((
        Av1Obu {
            kind,
            temporal_id,
            spatial_id,
            has_size_field: true,
            offset: header_offset,
            payload_offset,
            payload: &bytes[payload_offset..payload_end],
        },
        payload_end,
    ))
}

/// Read AV1 `leb128()` starting at `offset`, returning `(value, byte_count)`.
pub fn read_leb128(bytes: &[u8], offset: usize) -> Result<(u64, usize), Av1ObuError> {
    let mut value = 0u64;
    for index in 0..8usize {
        let pos = offset + index;
        let byte = *bytes.get(pos).ok_or(Av1ObuError::TruncatedSize { offset: pos })?;
        value |= u64::from(byte & 0x7f) << (index * 7);
        if byte & 0x80 == 0 {
            return Ok((value, index + 1));
        }
    }
    Err(Av1ObuError::Leb128Overflow { offset: offset + 8 })
}

#[cfg(test)]
#[path = "../../tests/decode/container/obu.rs"]
mod tests;

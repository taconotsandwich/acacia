use std::ops::Range;

#[cfg(test)]
const OBU_SEQUENCE_HEADER: u8 = 1;
#[cfg(test)]
const OBU_FRAME_HEADER: u8 = 3;
const OBU_TILE_GROUP: u8 = 4;
const OBU_FRAME: u8 = 6;

/// One structurally bounded low-overhead AV1 OBU.
#[derive(Clone, Debug)]
pub(super) struct Obu {
    /// The four-bit OBU type from the header.
    pub(super) kind: u8,
    /// The payload only, excluding the OBU header and its LEB128 size.
    pub(super) payload: Range<usize>,
}

impl Obu {
    /// Whether this OBU contains coded tile data suitable for payload damage.
    pub(super) fn contains_coded_frame_data(&self) -> bool {
        matches!(self.kind, OBU_TILE_GROUP | OBU_FRAME)
    }

    /// Whether this frame header presents a previously decoded reference.
    #[cfg(test)]
    pub(super) fn shows_existing_frame(&self, packet: &[u8]) -> bool {
        matches!(self.kind, OBU_FRAME_HEADER | OBU_FRAME)
            && packet
                .get(self.payload.start)
                .is_some_and(|first| first & 0x80 != 0)
    }
}

/// Parse the self-sized OBUs carried by one WebM AV1 packet.
pub(super) fn parse(packet: &[u8]) -> Result<Vec<Obu>, String> {
    let mut cursor = 0usize;
    let mut parsed = Vec::new();
    while cursor < packet.len() {
        let header = *packet
            .get(cursor)
            .ok_or_else(|| "AV1 packet ends before its OBU header".to_owned())?;
        if header & 0x80 != 0 || header & 0x01 != 0 {
            return Err("AV1 OBU has a set forbidden or reserved bit".to_owned());
        }
        let kind = (header >> 3) & 0x0f;
        let extension = header & 0x04 != 0;
        let has_size = header & 0x02 != 0;
        if !has_size {
            return Err("AV1 WebM packet contains an OBU without a size field".to_owned());
        }
        cursor += 1;
        if extension {
            cursor = cursor
                .checked_add(1)
                .filter(|end| *end <= packet.len())
                .ok_or_else(|| "AV1 packet ends inside its OBU extension".to_owned())?;
        }
        let (payload_len, length_bytes) = read_leb128(packet, cursor)?;
        let payload_start = cursor
            .checked_add(length_bytes)
            .ok_or_else(|| "AV1 OBU payload offset overflows usize".to_owned())?;
        let payload_len = usize::try_from(payload_len)
            .map_err(|_| "AV1 OBU payload is too large for this host".to_owned())?;
        let payload_end = payload_start
            .checked_add(payload_len)
            .filter(|end| *end <= packet.len())
            .ok_or_else(|| "AV1 packet ends inside an OBU payload".to_owned())?;
        parsed.push(Obu {
            kind,
            payload: payload_start..payload_end,
        });
        cursor = payload_end;
    }
    Ok(parsed)
}

/// Read the three-bit AV1 sequence profile when a packet carries its header.
#[cfg(test)]
pub(super) fn sequence_profile(packet: &[u8]) -> Result<Option<u8>, String> {
    let sequence = parse(packet)?
        .into_iter()
        .find(|obu| obu.kind == OBU_SEQUENCE_HEADER);
    let Some(sequence) = sequence else {
        return Ok(None);
    };
    let first = packet
        .get(sequence.payload.start)
        .ok_or_else(|| "AV1 sequence header has no profile bits".to_owned())?;
    Ok(Some(first >> 5))
}

fn read_leb128(bytes: &[u8], offset: usize) -> Result<(u64, usize), String> {
    let mut value = 0u64;
    for index in 0..8usize {
        let byte = *bytes
            .get(offset + index)
            .ok_or_else(|| "AV1 packet ends inside an OBU size".to_owned())?;
        value |= u64::from(byte & 0x7f) << (index * 7);
        if byte & 0x80 == 0 {
            return Ok((value, index + 1));
        }
    }
    Err("AV1 OBU size exceeds eight LEB128 bytes".to_owned())
}

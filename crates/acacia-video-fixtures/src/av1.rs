use std::ops::Range;

use acacia_video::decode::container::obu::{Av1ObuError, parse_obu};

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
            && packet.get(self.payload.start).is_some_and(|first| first & 0x80 != 0)
    }
}

/// Parse the self-sized OBUs carried by one WebM AV1 packet.
pub(super) fn parse(packet: &[u8]) -> Result<Vec<Obu>, String> {
    let mut cursor = 0usize;
    let mut parsed = Vec::new();
    while cursor < packet.len() {
        let (obu, next) = parse_obu(packet, cursor).map_err(|err| match err {
            Av1ObuError::ForbiddenBit { .. } | Av1ObuError::ReservedBit { .. } => {
                "AV1 OBU has a set forbidden or reserved bit".to_owned()
            }
            Av1ObuError::TruncatedExtension { .. } | Av1ObuError::ExtensionReservedBits { .. } => {
                "AV1 packet ends inside its OBU extension".to_owned()
            }
            Av1ObuError::TruncatedSize { .. } => "AV1 packet ends inside an OBU size".to_owned(),
            Av1ObuError::Leb128Overflow { .. } => "AV1 OBU size exceeds eight LEB128 bytes".to_owned(),
            Av1ObuError::SizeExceedsHost { .. } => "AV1 OBU payload is too large for this host".to_owned(),
            Av1ObuError::PayloadExceedsPacket { .. } => "AV1 packet ends inside an OBU payload".to_owned(),
        })?;
        if !obu.has_size_field {
            return Err("AV1 WebM packet contains an OBU without a size field".to_owned());
        }
        parsed.push(Obu {
            kind: obu.kind,
            payload: obu.payload_offset..next,
        });
        cursor = next;
    }
    Ok(parsed)
}

/// Read the three-bit AV1 sequence profile when a packet carries its header.
#[cfg(test)]
pub(super) fn sequence_profile(packet: &[u8]) -> Result<Option<u8>, String> {
    let sequence = parse(packet)?.into_iter().find(|obu| obu.kind == OBU_SEQUENCE_HEADER);
    let Some(sequence) = sequence else {
        return Ok(None);
    };
    let first = packet
        .get(sequence.payload.start)
        .ok_or_else(|| "AV1 sequence header has no profile bits".to_owned())?;
    Ok(Some(first >> 5))
}

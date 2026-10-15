//! Just enough AV1 bitstream parsing to find a packet a decoder can start on.
//!
//! Seeking needs to know where the random-access points are, and neither
//! demuxer will say: Symphonia's packets carry no keyframe flag, and its
//! Matroska seek is frame-accurate rather than keyframe-accurate, so asking it
//! for a time lands wherever that time is rather than on something startable.
//!
//! The bitstream itself answers. AV1 in Matroska and MP4 uses the low-overhead
//! format -- a run of OBUs, each with a one-byte header and a length -- and an
//! encoder emits a sequence header immediately before every keyframe so the
//! stream can be entered there. That is what a random-access point *is* in
//! practice, and it is what the container's own cue points and sync samples
//! record, so recognising it needs the header byte and nothing else. Reading
//! the frame header instead would mean carrying sequence-header state to
//! interpret it, for the same answer.

/// `obu_type` values from the AV1 specification, section 6.2.2.
const OBU_SEQUENCE_HEADER: u8 = 1;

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
    let (size, rest) = leb128(rest)?;
    let size = usize::try_from(size).ok()?;
    let rest = rest.get(size..)?;
    Some((obu_type, rest))
}

/// AV1's `leb128()`: little-endian base 128, at most eight bytes.
fn leb128(bytes: &[u8]) -> Option<(u64, &[u8])> {
    let mut value = 0u64;
    for index in 0..8 {
        let byte = *bytes.get(index)?;
        value |= u64::from(byte & 0x7f) << (index * 7);
        if byte & 0x80 == 0 {
            return Some((value, &bytes[index + 1..]));
        }
    }
    None
}

#[cfg(test)]
#[path = "../../tests/decode/container/obu.rs"]
mod tests;

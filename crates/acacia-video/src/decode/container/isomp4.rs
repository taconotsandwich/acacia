use crate::decode::InterruptFlag;
use crate::source::VideoSource;

const VISUAL_SAMPLE_ENTRY_HEADER_SIZE: u64 = 78;
/// Decoder configuration is small; this keeps a malformed atom from turning
/// metadata discovery into an allocation sized like the whole source.
const MAX_CONFIGURATION_RECORD_SIZE: u64 = 1024 * 1024;
const MAX_CONFIGURATION_RECORDS: usize = 16;

struct Input<'a> {
    source: &'a dyn VideoSource,
    interrupt: &'a InterruptFlag,
}

#[derive(Clone, Copy)]
struct BoxRegion {
    kind: [u8; 4],
    payload_start: u64,
    end: u64,
}

/// Recover the AV1 configuration records Symphonia's MP4 reader does not keep.
///
/// Symphonia recognizes the `av01` sample entry but skips its `av1C` children.
/// A hardware decoder cannot reconstruct its session without those bytes, so
/// the narrow box path that owns them is read directly. Failure stays an empty
/// result because missing metadata did not previously make software decoding
/// reject a container.
pub(super) fn av1_configurations(
    source: &dyn VideoSource,
    track_id: u32,
    interrupt: &InterruptFlag,
) -> Vec<Vec<u8>> {
    let input = Input { source, interrupt };
    find_configurations(&input, track_id).unwrap_or_default()
}

fn find_configurations(input: &Input<'_>, track_id: u32) -> Option<Vec<Vec<u8>>> {
    let moov = find_child(input, 0, input.source.size(), *b"moov")?;
    let track = find_track(input, moov, track_id)?;
    let mdia = find_child(input, track.payload_start, track.end, *b"mdia")?;
    let minf = find_child(input, mdia.payload_start, mdia.end, *b"minf")?;
    let stbl = find_child(input, minf.payload_start, minf.end, *b"stbl")?;
    let stsd = find_child(input, stbl.payload_start, stbl.end, *b"stsd")?;
    Some(configurations_in_sample_description(input, stsd))
}

fn find_track(input: &Input<'_>, moov: BoxRegion, track_id: u32) -> Option<BoxRegion> {
    let mut cursor = moov.payload_start;
    while cursor < moov.end {
        let child = box_at(input, cursor, moov.end)?;
        if child.kind == *b"trak" && track_identifier(input, child) == Some(track_id) {
            return Some(child);
        }
        cursor = child.end;
    }
    None
}

fn track_identifier(input: &Input<'_>, track: BoxRegion) -> Option<u32> {
    let header = find_child(input, track.payload_start, track.end, *b"tkhd")?;
    let version = input.read_array::<1>(header.payload_start, header.end)?[0];
    let id_offset = match version {
        0 => 12,
        1 => 20,
        _ => return None,
    };
    let offset = header.payload_start.checked_add(id_offset)?;
    Some(u32::from_be_bytes(
        input.read_array::<4>(offset, header.end)?,
    ))
}

fn configurations_in_sample_description(input: &Input<'_>, description: BoxRegion) -> Vec<Vec<u8>> {
    let Some(header) = input.read_array::<8>(description.payload_start, description.end) else {
        return Vec::new();
    };
    let entry_count = u32::from_be_bytes([header[4], header[5], header[6], header[7]]);
    let Some(mut cursor) = description.payload_start.checked_add(8) else {
        return Vec::new();
    };
    let mut configurations = Vec::new();
    let mut configuration_bytes = 0u64;

    for _ in 0..entry_count {
        let Some(entry) = box_at(input, cursor, description.end) else {
            return configurations;
        };
        if entry.kind == *b"av01" {
            let Some(configuration) = configuration_in_av1_entry(input, entry) else {
                cursor = entry.end;
                continue;
            };
            let Some(next_bytes) = configuration_bytes
                .checked_add(u64::try_from(configuration.len()).unwrap_or(u64::MAX))
            else {
                return configurations;
            };
            if configurations.len() == MAX_CONFIGURATION_RECORDS
                || next_bytes > MAX_CONFIGURATION_RECORD_SIZE
            {
                return configurations;
            }
            configuration_bytes = next_bytes;
            configurations.push(configuration);
        }
        cursor = entry.end;
    }
    configurations
}

fn configuration_in_av1_entry(input: &Input<'_>, entry: BoxRegion) -> Option<Vec<u8>> {
    let mut cursor = entry
        .payload_start
        .checked_add(VISUAL_SAMPLE_ENTRY_HEADER_SIZE)
        .filter(|start| *start <= entry.end)?;

    while cursor < entry.end {
        let child = box_at(input, cursor, entry.end)?;
        if child.kind == *b"av1C" {
            // An AV1 sample entry has one configuration box. Reading later
            // duplicates would add no decoder state and permit one entry to
            // multiply allocations through malformed metadata.
            return input.read_region(child.payload_start, child.end);
        }
        cursor = child.end;
    }
    None
}

fn find_child(input: &Input<'_>, start: u64, end: u64, kind: [u8; 4]) -> Option<BoxRegion> {
    let mut cursor = start;
    while cursor < end {
        let child = box_at(input, cursor, end)?;
        if child.kind == kind {
            return Some(child);
        }
        cursor = child.end;
    }
    None
}

fn box_at(input: &Input<'_>, offset: u64, parent_end: u64) -> Option<BoxRegion> {
    let header = input.read_array::<8>(offset, parent_end)?;
    let size32 = u32::from_be_bytes([header[0], header[1], header[2], header[3]]);
    let kind = [header[4], header[5], header[6], header[7]];
    let (size, header_size) = match size32 {
        0 => (parent_end.checked_sub(offset)?, 8),
        1 => {
            let extended = input.read_array::<8>(offset.checked_add(8)?, parent_end)?;
            (u64::from_be_bytes(extended), 16)
        }
        size => (u64::from(size), 8),
    };
    if size < header_size {
        return None;
    }
    let end = offset.checked_add(size)?;
    if end > parent_end {
        return None;
    }
    Some(BoxRegion {
        kind,
        payload_start: offset.checked_add(header_size)?,
        end,
    })
}

impl Input<'_> {
    fn read_region(&self, start: u64, end: u64) -> Option<Vec<u8>> {
        let len = end.checked_sub(start)?;
        if len > MAX_CONFIGURATION_RECORD_SIZE || self.interrupt.is_set() {
            return None;
        }
        let len = usize::try_from(len).ok()?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(len).ok()?;
        bytes.resize(len, 0);
        (self.source.read_at(start, &mut bytes).ok()? == len).then_some(bytes)
    }

    fn read_array<const N: usize>(&self, offset: u64, end: u64) -> Option<[u8; N]> {
        let read_end = offset.checked_add(u64::try_from(N).ok()?)?;
        if read_end > end || self.interrupt.is_set() {
            return None;
        }
        let mut bytes = [0; N];
        (self.source.read_at(offset, &mut bytes).ok()? == N).then_some(bytes)
    }
}

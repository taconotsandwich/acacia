use super::*;

pub(crate) fn video_packet_payload(bytes: &[u8]) -> Result<std::ops::Range<usize>, String> {
    let segment = children(bytes, 0..bytes.len())
        .find(|element| element.id == SEGMENT)
        .ok_or_else(|| "WebM has no Segment element".to_owned())?;
    let video_track = video_track_number(bytes, segment)?;
    let mut cursor = segment.data_start;
    while cursor < bytes.len() {
        let element = declared_element(bytes, cursor)?;
        if element.id == CLUSTER {
            let available_end = element.data_end.unwrap_or(bytes.len()).min(bytes.len());
            if let Some(payload) =
                incomplete_video_block(bytes, element.data_start..available_end, video_track)?
            {
                return Ok(payload);
            }
        }
        match element.data_end {
            Some(end) if end <= bytes.len() => cursor = end,
            Some(_) => return Err("WebM ends inside a non-Cluster Segment element".to_owned()),
            None => break,
        }
    }
    Err("WebM EOF is not inside a declared video packet payload".to_owned())
}

fn incomplete_video_block(
    bytes: &[u8],
    range: std::ops::Range<usize>,
    video_track: u64,
) -> Result<Option<std::ops::Range<usize>>, String> {
    let mut cursor = range.start;
    while cursor < range.end {
        let element = declared_element(bytes, cursor)?;
        let available_end = element.data_end.unwrap_or(range.end).min(range.end);
        let incomplete = element.data_end.is_some_and(|end| end > range.end);
        if incomplete && matches!(element.id, SIMPLE_BLOCK | BLOCK) {
            let declared_end = element
                .data_end
                .expect("incomplete element has a declared end");
            return declared_block_payload(bytes, element.data_start, declared_end, video_track);
        }
        if element.id == BLOCK_GROUP {
            if let Some(payload) =
                incomplete_video_block(bytes, element.data_start..available_end, video_track)?
            {
                return Ok(Some(payload));
            }
        }
        if incomplete {
            return Err(format!(
                "WebM EOF lies inside non-packet element {:#x}",
                element.id
            ));
        }
        let Some(end) = element.data_end else {
            return Err(format!(
                "WebM Cluster child {:#x} has unknown size",
                element.id
            ));
        };
        cursor = end;
    }
    Ok(None)
}

fn declared_block_payload(
    bytes: &[u8],
    data_start: usize,
    data_end: usize,
    video_track: u64,
) -> Result<Option<std::ops::Range<usize>>, String> {
    let (track, track_width) = read_vint(bytes, data_start, false)
        .ok_or_else(|| "truncated Matroska block has an invalid track-number vint".to_owned())?;
    if track != video_track {
        return Ok(None);
    }
    let flags_offset = data_start
        .checked_add(track_width + 2)
        .filter(|offset| *offset < bytes.len())
        .ok_or_else(|| "truncated video block ends inside its header".to_owned())?;
    if bytes[flags_offset] & 0x06 != 0 {
        return Err("truncated fixture video block unexpectedly uses lacing".to_owned());
    }
    let payload_start = flags_offset + 1;
    if payload_start >= data_end {
        return Err("truncated video block has no declared codec payload".to_owned());
    }
    Ok(Some(payload_start..data_end))
}

struct DeclaredElement {
    id: u64,
    data_start: usize,
    data_end: Option<usize>,
}

fn declared_element(bytes: &[u8], start: usize) -> Result<DeclaredElement, String> {
    let (id, id_len) = read_vint(bytes, start, true)
        .ok_or_else(|| "WebM ends inside an EBML element ID".to_owned())?;
    let size_start = start
        .checked_add(id_len)
        .ok_or_else(|| "EBML element header offset overflows".to_owned())?;
    let (encoded_size, size_len) = read_vint(bytes, size_start, false)
        .ok_or_else(|| "WebM ends inside an EBML element size".to_owned())?;
    let data_start = size_start
        .checked_add(size_len)
        .ok_or_else(|| "EBML element data offset overflows".to_owned())?;
    let unknown_size = encoded_size == (1u64 << (size_len * 7)) - 1;
    let data_end = if unknown_size {
        None
    } else {
        let size = usize::try_from(encoded_size)
            .map_err(|_| "EBML element size does not fit usize".to_owned())?;
        Some(
            data_start
                .checked_add(size)
                .ok_or_else(|| "EBML element end overflows usize".to_owned())?,
        )
    };
    Ok(DeclaredElement {
        id,
        data_start,
        data_end,
    })
}

use crate::decode::limits::{MAX_HEADER_BYTES, MAX_HEADER_ELEMENTS, MAX_MATROSKA_TAG_BYTES};
use crate::decode::{InterruptFlag, VideoError};
use crate::source::VideoSource;

const EBML: u64 = 0x1a45_dfa3;
const SEGMENT: u64 = 0x1853_8067;
const TAGS: u64 = 0x1254_c367;
const CLUSTER: u64 = 0x1f43_b675;
const MAX_ELEMENT_HEADER_BYTES: usize = 12;

pub(super) fn validate(source: &dyn VideoSource, interrupt: &InterruptFlag) -> Result<(), VideoError> {
    let source_size = source.size();
    let mut magic = [0; 4];
    let count = source
        .read_at(0, &mut magic)
        .map_err(|error| VideoError::SourceUnavailable(format!("read container header: {error}")))?;
    if count != magic.len() || u32::from_be_bytes(magic) != EBML as u32 {
        return Ok(());
    }
    let Some(ebml) = read_element(source, 0, source_size, interrupt)? else {
        return Err(malformed("WebM header ends inside its EBML element"));
    };
    debug_assert_eq!(ebml.id, EBML);
    let ebml_end = required_end(ebml, source_size, "EBML header")?;
    let segment = read_element(source, ebml_end, source_size, interrupt)?
        .ok_or_else(|| malformed("WebM header has no Segment element"))?;
    if segment.id != SEGMENT {
        return Err(malformed(format!(
            "WebM header expected Segment at byte {ebml_end}, found element {:#x}",
            segment.id
        )));
    }

    let segment_end = segment.end.unwrap_or(source_size).min(source_size);
    let mut cursor = segment.content;
    let mut elements = 0;
    let mut saw_cluster = false;
    let mut metadata_bytes: u64 = 0;
    while cursor < segment_end {
        elements += 1;
        if elements > MAX_HEADER_ELEMENTS {
            return Err(limit(format!(
                "WebM header exceeds the {MAX_HEADER_ELEMENTS}-element limit"
            )));
        }
        let element = read_element(source, cursor, segment_end, interrupt)?
            .ok_or_else(|| malformed(format!("WebM header ends at byte {cursor}")))?;
        if element.id == CLUSTER {
            saw_cluster = true;
            let Some(end) = element.end else {
                return Ok(());
            };
            if end > segment_end {
                return Ok(());
            }
            cursor = end;
            continue;
        }
        let size = element
            .size
            .ok_or_else(|| malformed(format!("WebM element {:#x} has unknown size", element.id)))?;
        if element.id == TAGS {
            metadata_bytes = metadata_bytes
                .checked_add(size)
                .ok_or_else(|| limit("WebM metadata size overflow"))?;
            if metadata_bytes > MAX_MATROSKA_TAG_BYTES {
                return Err(limit(format!(
                    "WebM metadata size is {metadata_bytes} bytes, over the runtime limit of \
                     {MAX_MATROSKA_TAG_BYTES} bytes"
                )));
            }
        }
        let end = required_end(element, segment_end, "WebM header element")?;
        let header_bytes = end.saturating_sub(segment.content);
        if !saw_cluster && header_bytes > MAX_HEADER_BYTES as u64 {
            return Err(limit(format!(
                "WebM header size exceeds the {MAX_HEADER_BYTES}-byte runtime limit"
            )));
        }
        if end <= cursor {
            return Err(malformed(format!(
                "WebM element {:#x} does not advance past byte {cursor}",
                element.id
            )));
        }
        cursor = end;
    }
    if saw_cluster {
        Ok(())
    } else {
        Err(malformed("WebM header has no media cluster"))
    }
}

#[derive(Clone, Copy)]
struct Element {
    id: u64,
    content: u64,
    size: Option<u64>,
    end: Option<u64>,
}

fn read_element(
    source: &dyn VideoSource,
    offset: u64,
    parent_end: u64,
    interrupt: &InterruptFlag,
) -> Result<Option<Element>, VideoError> {
    if offset >= parent_end {
        return Ok(None);
    }
    if interrupt.is_set() {
        return Err(VideoError::Interrupted);
    }
    let available = parent_end.saturating_sub(offset);
    let wanted = usize::try_from(available.min(MAX_ELEMENT_HEADER_BYTES as u64)).unwrap_or(MAX_ELEMENT_HEADER_BYTES);
    let mut bytes = [0; MAX_ELEMENT_HEADER_BYTES];
    let count = source
        .read_at(offset, &mut bytes[..wanted])
        .map_err(|error| VideoError::SourceUnavailable(format!("read WebM header at byte {offset}: {error}")))?;
    if count > wanted {
        return Err(malformed(format!(
            "WebM source returned {count} bytes into a {wanted}-byte header buffer"
        )));
    }
    if count == 0 {
        return Ok(None);
    }
    let (id_width, id) = variable_integer(&bytes[..count], 4, false)
        .ok_or_else(|| malformed(format!("WebM element ID is truncated at byte {offset}")))?;
    let id = id.ok_or_else(|| malformed(format!("WebM element ID is unknown at byte {offset}")))?;
    let (size_width, size) = variable_integer(&bytes[id_width..count], 8, true)
        .ok_or_else(|| malformed(format!("WebM element size is truncated at byte {offset}")))?;
    let header = id_width
        .checked_add(size_width)
        .ok_or_else(|| malformed("WebM element header length overflow"))?;
    let content = offset
        .checked_add(header as u64)
        .ok_or_else(|| malformed("WebM element offset overflow"))?;
    let end = size
        .map(|size| {
            content
                .checked_add(size)
                .ok_or_else(|| malformed("WebM element size overflow"))
        })
        .transpose()?;
    Ok(Some(Element { id, content, size, end }))
}

fn required_end(element: Element, parent_end: u64, what: &str) -> Result<u64, VideoError> {
    let end = element
        .end
        .ok_or_else(|| malformed(format!("{what} has unknown size")))?;
    if end > parent_end {
        return Err(malformed(format!(
            "{what} {:#x} ends at byte {end}, past its {parent_end}-byte boundary",
            element.id
        )));
    }
    Ok(end)
}

fn variable_integer(bytes: &[u8], max_width: usize, size: bool) -> Option<(usize, Option<u64>)> {
    let first = *bytes.first()?;
    let width = first.leading_zeros() as usize + 1;
    if width > max_width || width > bytes.len() {
        return None;
    }
    let marker = 1u8 << (8 - width);
    let mut value = if size { first & !marker } else { first } as u64;
    for byte in &bytes[1..width] {
        value = (value << 8) | u64::from(*byte);
    }
    if size {
        let unknown = (1u64 << (width * 7)) - 1;
        if value == unknown {
            return Some((width, None));
        }
    }
    Some((width, Some(value)))
}

fn malformed(message: impl Into<String>) -> VideoError {
    VideoError::Decode(format!("read WebM header: {}", message.into()))
}

fn limit(message: impl Into<String>) -> VideoError {
    VideoError::Unsupported(message.into())
}

#[cfg(test)]
#[path = "../../tests/decode/container/header.rs"]
mod tests;

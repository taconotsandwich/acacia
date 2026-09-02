//! Display geometry carried by a Matroska video track.
//!
//! Symphonia deliberately exposes only coded width and height from Matroska's
//! `Video` element. The display dimensions and projection pose stay in the
//! container, so the runtime reads that small part of EBML itself. This is not
//! a second demuxer: it never enters a media cluster and recognizes only the
//! elements needed to describe pixel shape and a quarter-turn.

use crate::decode::limits::MAX_HEADER_BYTES;
use crate::decode::{DisplayGeometry, InterruptFlag, Rotation};
use crate::source::VideoSource;

/// An additional CPU bound for a prefix made entirely of empty EBML elements.
const MAX_ELEMENTS: usize = 8_192;

const SEGMENT: u64 = 0x1853_8067;
const TRACKS: u64 = 0x1654_ae6b;
const CLUSTER: u64 = 0x1f43_b675;
const TRACK_ENTRY: u64 = 0xae;
const TRACK_TYPE: u64 = 0x83;
const VIDEO: u64 = 0xe0;
const PIXEL_WIDTH: u64 = 0xb0;
const PIXEL_HEIGHT: u64 = 0xba;
const DISPLAY_WIDTH: u64 = 0x54b0;
const DISPLAY_HEIGHT: u64 = 0x54ba;
const PROJECTION: u64 = 0x7670;
const PROJECTION_TYPE: u64 = 0x7671;
const PROJECTION_POSE_ROLL: u64 = 0x7675;

/// Read the first Matroska video track's display geometry.
///
/// Identity is the safe answer for another container, a header beyond the
/// bounded prefix, an I/O failure, or malformed geometry. Container probing
/// still gives the caller the named format error in those cases; this helper
/// only declines to transform a picture it cannot describe with confidence.
pub(super) fn read(source: &dyn VideoSource, interrupt: &InterruptFlag) -> DisplayGeometry {
    if interrupt.is_set() {
        return DisplayGeometry::default();
    }
    let wanted = source.size().min(MAX_HEADER_BYTES as u64) as usize;
    if wanted == 0 {
        return DisplayGeometry::default();
    }
    let mut bytes = vec![0; wanted];
    if interrupt.is_set() {
        return DisplayGeometry::default();
    }
    let Ok(count) = source.read_at(0, &mut bytes) else {
        return DisplayGeometry::default();
    };
    if count > bytes.len() {
        return DisplayGeometry::default();
    }
    bytes.truncate(count);
    let source_size = usize::try_from(source.size()).unwrap_or(usize::MAX);
    parse(&bytes, source_size).unwrap_or_default()
}

#[derive(Clone, Copy)]
struct Element {
    id: u64,
    content: usize,
    end: usize,
}

struct Budget {
    remaining: usize,
}

impl Budget {
    fn take(&mut self) -> Option<()> {
        self.remaining = self.remaining.checked_sub(1)?;
        Some(())
    }
}

#[derive(Default)]
struct VideoFields {
    pixel_width: Option<u64>,
    pixel_height: Option<u64>,
    display_width: Option<u64>,
    display_height: Option<u64>,
    projection_type: Option<u64>,
    pose_roll: Option<f64>,
}

fn parse(bytes: &[u8], source_size: usize) -> Option<DisplayGeometry> {
    let mut budget = Budget {
        remaining: MAX_ELEMENTS,
    };
    let mut cursor = 0;
    while cursor < bytes.len().min(source_size) {
        let element = element(bytes, cursor, source_size, &mut budget)?;
        if element.id == SEGMENT {
            return parse_segment(bytes, element, &mut budget);
        }
        // An EBML header is the only ordinary root element before Segment.
        // Unknown root elements are skipped by their stated length too.
        if element.end <= cursor || element.end > bytes.len() {
            return None;
        }
        cursor = element.end;
    }
    None
}

fn parse_segment(bytes: &[u8], segment: Element, budget: &mut Budget) -> Option<DisplayGeometry> {
    let mut cursor = segment.content;
    while cursor < segment.end {
        let child = element(bytes, cursor, segment.end, budget)?;
        match child.id {
            TRACKS => {
                if child.end > bytes.len() {
                    return None;
                }
                return parse_tracks(bytes, child, budget);
            }
            // Tracks precede media clusters in Matroska. Crossing into one
            // would turn this header reader into an unbounded media scan.
            CLUSTER => return None,
            _ => {}
        }
        if child.end <= cursor || child.end > bytes.len() {
            return None;
        }
        cursor = child.end;
    }
    None
}

fn parse_tracks(bytes: &[u8], tracks: Element, budget: &mut Budget) -> Option<DisplayGeometry> {
    let mut cursor = tracks.content;
    while cursor < tracks.end {
        let child = element(bytes, cursor, tracks.end, budget)?;
        if child.id == TRACK_ENTRY {
            if let Some(geometry) = parse_track_entry(bytes, child, budget) {
                return Some(geometry);
            }
        }
        if child.end <= cursor {
            return None;
        }
        cursor = child.end;
    }
    None
}

fn parse_track_entry(bytes: &[u8], entry: Element, budget: &mut Budget) -> Option<DisplayGeometry> {
    let mut track_type = None;
    let mut video = None;
    let mut malformed_video = false;
    let mut cursor = entry.content;
    while cursor < entry.end {
        let child = element(bytes, cursor, entry.end, budget)?;
        match child.id {
            TRACK_TYPE => track_type = Some(read_uint(bytes, child)?),
            VIDEO => match parse_video(bytes, child, budget) {
                Some(geometry) => video = Some(geometry),
                None => malformed_video = true,
            },
            _ => {}
        }
        if child.end <= cursor {
            return None;
        }
        cursor = child.end;
    }
    (track_type == Some(1)).then(|| {
        if malformed_video {
            DisplayGeometry::default()
        } else {
            video.unwrap_or_default()
        }
    })
}

fn parse_video(bytes: &[u8], video: Element, budget: &mut Budget) -> Option<DisplayGeometry> {
    let mut fields = VideoFields::default();
    let mut cursor = video.content;
    while cursor < video.end {
        let child = element(bytes, cursor, video.end, budget)?;
        match child.id {
            PIXEL_WIDTH => fields.pixel_width = Some(read_uint(bytes, child)?),
            PIXEL_HEIGHT => fields.pixel_height = Some(read_uint(bytes, child)?),
            DISPLAY_WIDTH => fields.display_width = Some(read_uint(bytes, child)?),
            DISPLAY_HEIGHT => fields.display_height = Some(read_uint(bytes, child)?),
            PROJECTION => parse_projection(bytes, child, budget, &mut fields)?,
            _ => {}
        }
        if child.end <= cursor {
            return None;
        }
        cursor = child.end;
    }
    geometry(fields)
}

fn parse_projection(
    bytes: &[u8],
    projection: Element,
    budget: &mut Budget,
    fields: &mut VideoFields,
) -> Option<()> {
    let mut cursor = projection.content;
    while cursor < projection.end {
        let child = element(bytes, cursor, projection.end, budget)?;
        match child.id {
            PROJECTION_TYPE => fields.projection_type = Some(read_uint(bytes, child)?),
            PROJECTION_POSE_ROLL => fields.pose_roll = Some(read_float(bytes, child)?),
            _ => {}
        }
        if child.end <= cursor {
            return None;
        }
        cursor = child.end;
    }
    Some(())
}

fn geometry(fields: VideoFields) -> Option<DisplayGeometry> {
    let pixel_width = fields.pixel_width.filter(|value| *value > 0)? as f64;
    let pixel_height = fields.pixel_height.filter(|value| *value > 0)? as f64;
    let display_pair = fields.display_width.zip(fields.display_height);
    if fields.display_width.is_some() != fields.display_height.is_some() {
        return None;
    }

    let mut geometry = DisplayGeometry::default();
    if let Some((display_width, display_height)) = display_pair {
        if display_width == 0 || display_height == 0 {
            return None;
        }
        let aspect = (display_width as f64 / display_height as f64) / (pixel_width / pixel_height);
        if !aspect.is_finite() || aspect <= 0.0 || aspect > f32::MAX as f64 {
            return None;
        }
        geometry.pixel_aspect_ratio = aspect as f32;
    }

    // Projection type zero is rectangular, and is the default when omitted.
    // Other projection types use roll as spherical orientation rather than a
    // flat-picture transform, so applying it here would change its meaning.
    if fields.projection_type.unwrap_or(0) == 0 {
        if let Some(roll) = fields.pose_roll.filter(|roll| roll.is_finite()) {
            geometry.rotation = Rotation::from_degrees_clockwise(-roll).unwrap_or_default();
        }
    }
    Some(geometry)
}

fn element(bytes: &[u8], offset: usize, parent_end: usize, budget: &mut Budget) -> Option<Element> {
    budget.take()?;
    if offset >= parent_end {
        return None;
    }
    let (id_width, id) = variable_integer(bytes, offset, 4, false)?;
    let id = id?;
    let size_offset = offset.checked_add(id_width)?;
    let (size_width, size) = variable_integer(bytes, size_offset, 8, true)?;
    let content = size_offset.checked_add(size_width)?;
    if content > parent_end {
        return None;
    }
    let end = match size {
        Some(size) => content.checked_add(usize::try_from(size).ok()?)?,
        None => parent_end,
    };
    if end > parent_end {
        return None;
    }
    Some(Element { id, content, end })
}

/// Decode an EBML ID or size. An unknown-sized element is `None`.
fn variable_integer(
    bytes: &[u8],
    offset: usize,
    maximum_width: usize,
    clear_marker: bool,
) -> Option<(usize, Option<u64>)> {
    let first = *bytes.get(offset)?;
    if first == 0 {
        return None;
    }
    let width = first.leading_zeros() as usize + 1;
    if width > maximum_width {
        return None;
    }
    let data = bytes.get(offset..offset.checked_add(width)?)?;
    let marker_mask = 0x80u8 >> (width - 1);
    let mut value = if clear_marker {
        u64::from(first & !marker_mask)
    } else {
        u64::from(first)
    };
    for byte in &data[1..] {
        value = (value << 8) | u64::from(*byte);
    }
    if clear_marker {
        let unknown = (1u64 << (width * 7)) - 1;
        Some((width, (value != unknown).then_some(value)))
    } else {
        Some((width, Some(value)))
    }
}

fn read_uint(bytes: &[u8], element: Element) -> Option<u64> {
    let data = bytes.get(element.content..element.end)?;
    if data.is_empty() || data.len() > 8 {
        return None;
    }
    Some(
        data.iter()
            .fold(0u64, |value, byte| (value << 8) | u64::from(*byte)),
    )
}

fn read_float(bytes: &[u8], element: Element) -> Option<f64> {
    let data = bytes.get(element.content..element.end)?;
    match data {
        [a, b, c, d] => Some(f32::from_be_bytes([*a, *b, *c, *d]) as f64),
        [a, b, c, d, e, f, g, h] => Some(f64::from_be_bytes([*a, *b, *c, *d, *e, *f, *g, *h])),
        _ => None,
    }
}

#[cfg(test)]
#[path = "../../tests/decode/container/geometry.rs"]
mod tests;

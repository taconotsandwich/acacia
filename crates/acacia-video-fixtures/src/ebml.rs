use std::fs;
use std::path::Path;

use crate::spec::VideoSpec;

const SEGMENT: u64 = 0x1853_8067;
const SEEK_HEAD: u64 = 0x114d_9b74;
const TRACKS: u64 = 0x1654_ae6b;
const TRACK_ENTRY: u64 = 0xae;
const TRACK_NUMBER: u64 = 0xd7;
const TRACK_TYPE: u64 = 0x83;
const VIDEO: u64 = 0xe0;
#[cfg(test)]
const PIXEL_WIDTH: u64 = 0xb0;
#[cfg(test)]
const PIXEL_HEIGHT: u64 = 0xba;
#[cfg(test)]
const DISPLAY_WIDTH: u64 = 0x54b0;
#[cfg(test)]
const DISPLAY_HEIGHT: u64 = 0x54ba;
const CLUSTER: u64 = 0x1f43_b675;
const CUES: u64 = 0x1c53_bb6b;
const CRC32: u64 = 0xbf;
const VOID: u64 = 0xec;
const POSITION: u64 = 0xa7;
const SIMPLE_BLOCK: u64 = 0xa3;
const BLOCK_GROUP: u64 = 0xa0;
const BLOCK: u64 = 0xa1;
const REFERENCE_BLOCK: u64 = 0xfb;

/// The codec payload of one un-laced video block.
#[derive(Clone, Debug)]
pub(super) struct PacketPayload {
    /// Exact payload bytes, excluding EBML and Matroska block headers.
    pub(super) range: std::ops::Range<usize>,
    /// Whether the container marks the block as independently decodable.
    pub(super) key: bool,
}

/// Insert standard WebM geometry into a live container without relying on muxer padding.
///
/// `keep_live` states whether the finished media is meant to be a live stream.
/// Live muxing is how geometry is inserted at all, because an unknown-size
/// Segment carries no Cues and no absolute positions to invalidate. A fixture
/// that is not itself a live stream has its Segment closed again afterwards,
/// so what ships is an ordinary WebM.
pub(super) fn write_display_geometry(
    path: &Path,
    spec: &VideoSpec,
    keep_live: bool,
) -> Result<(), String> {
    if !spec.needs_display_geometry() {
        return Ok(());
    }
    let mut bytes = fs::read(path)
        .map_err(|error| format!("read {} for WebM geometry: {error}", path.display()))?;
    insert_display_geometry(&mut bytes, spec)
        .map_err(|error| format!("edit {} WebM geometry: {error}", path.display()))?;
    if !keep_live {
        close_segment_size(&mut bytes)
            .map_err(|error| format!("close {} WebM Segment: {error}", path.display()))?;
    }
    fs::write(path, bytes)
        .map_err(|error| format!("write {} WebM geometry: {error}", path.display()))
}

/// Replace a live Segment's unknown-size marker with the length it reached.
///
/// The marker and a written size occupy the same number of bytes, so closing
/// the Segment moves nothing after it and every position already in the file
/// stays correct.
fn close_segment_size(bytes: &mut [u8]) -> Result<(), String> {
    let segment = children(bytes, 0..bytes.len())
        .find(|element| element.id == SEGMENT)
        .ok_or_else(|| "file has no Segment element".to_owned())?;
    if !segment.unknown_size {
        return Ok(());
    }
    let size = bytes
        .len()
        .checked_sub(segment.data_start)
        .ok_or_else(|| "Segment begins past the end of the file".to_owned())?;
    let encoded = encode_size_width(size, segment.size_len)?;
    bytes[segment.size_start..segment.data_start].copy_from_slice(&encoded);
    Ok(())
}

fn insert_display_geometry(bytes: &mut Vec<u8>, spec: &VideoSpec) -> Result<(), String> {
    let needs_aspect_ratio = spec.pixel_aspect_ratio != (1, 1);
    let layout = find_video_layout(bytes)
        .ok_or_else(|| "file has no readable WebM video track".to_owned())?;
    if !layout.segment.unknown_size {
        return Err(
            "geometry insertion requires WebM live mode with an unknown-size Segment".to_owned(),
        );
    }
    neutralize_position_metadata(bytes, &layout)?;
    let mut geometry = Vec::new();
    if needs_aspect_ratio {
        geometry.extend(display_dimensions(spec)?);
    }
    if let Some(rotation) = spec.rotation_degrees_clockwise {
        geometry.extend(projection(rotation)?);
    }
    for (name, element) in [
        ("Video", layout.video),
        ("TrackEntry", layout.track_entry),
        ("Tracks", layout.tracks),
    ] {
        let new_size = element
            .size
            .checked_add(geometry.len())
            .ok_or_else(|| format!("WebM {name} size overflow"))?;
        let encoded_size = encode_size_width(new_size, element.size_len)
            .map_err(|error| format!("cannot grow WebM {name} for geometry: {error}"))?;
        bytes[element.size_start..element.data_start].copy_from_slice(&encoded_size);
    }
    bytes.splice(layout.video.data_end..layout.video.data_end, geometry);
    Ok(())
}

fn neutralize_position_metadata(bytes: &mut [u8], layout: &VideoLayout) -> Result<(), String> {
    let segment_children =
        children(bytes, layout.segment.data_start..layout.segment.data_end).collect::<Vec<_>>();
    if segment_children.iter().any(|element| element.id == CUES) {
        return Err("geometry insertion requires WebM live mode without Cues".to_owned());
    }
    if segment_children.iter().any(|element| element.id == CRC32) {
        return Err("geometry insertion requires a Segment without CRC-32".to_owned());
    }
    for cluster in segment_children
        .iter()
        .filter(|element| element.id == CLUSTER)
    {
        if children(bytes, cluster.data_start..cluster.data_end)
            .any(|element| element.id == POSITION)
        {
            return Err(
                "geometry insertion requires Clusters without absolute Position elements"
                    .to_owned(),
            );
        }
    }
    for (name, element) in [
        ("Tracks", layout.tracks),
        ("TrackEntry", layout.track_entry),
        ("Video", layout.video),
    ] {
        if children(bytes, element.data_start..element.data_end).any(|child| child.id == CRC32) {
            return Err(format!(
                "geometry insertion requires WebM {name} without CRC-32"
            ));
        }
    }
    for seek_head in segment_children
        .into_iter()
        .filter(|element| element.id == SEEK_HEAD)
    {
        let replacement = void_element(seek_head.data_end - seek_head.start)?;
        bytes[seek_head.start..seek_head.data_end].copy_from_slice(&replacement);
    }
    Ok(())
}

fn void_element(total_len: usize) -> Result<Vec<u8>, String> {
    for size_len in 1..=8 {
        let Some(payload_len) = total_len.checked_sub(1 + size_len) else {
            continue;
        };
        let Ok(size) = encode_size_width(payload_len, size_len) else {
            continue;
        };
        let mut element = vec![VOID as u8];
        element.extend(size);
        element.resize(total_len, 0);
        return Ok(element);
    }
    Err(format!(
        "WebM SeekHead is too small to replace with an equal-size Void ({total_len} bytes)"
    ))
}

/// Locate video packet payloads by walking Segment, Cluster, and Block elements.
pub(super) fn video_packet_payloads(bytes: &[u8]) -> Result<Vec<PacketPayload>, String> {
    let segment = children(bytes, 0..bytes.len())
        .find(|element| element.id == SEGMENT)
        .ok_or_else(|| "WebM has no Segment element".to_owned())?;
    let track_number = video_track_number(bytes, segment)?;
    let mut packets = Vec::new();
    for cluster in children(bytes, segment.data_start..segment.data_end)
        .filter(|element| element.id == CLUSTER)
    {
        for element in children(bytes, cluster.data_start..cluster.data_end) {
            match element.id {
                SIMPLE_BLOCK => {
                    if let Some(packet) = block_payload(bytes, element, track_number, None)? {
                        packets.push(packet);
                    }
                }
                BLOCK_GROUP => {
                    let fields =
                        children(bytes, element.data_start..element.data_end).collect::<Vec<_>>();
                    let key = !fields.iter().any(|field| field.id == REFERENCE_BLOCK);
                    for block in fields.into_iter().filter(|field| field.id == BLOCK) {
                        if let Some(packet) = block_payload(bytes, block, track_number, Some(key))?
                        {
                            packets.push(packet);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    if packets.is_empty() {
        return Err("WebM has no structurally readable video packet payloads".to_owned());
    }
    Ok(packets)
}

/// Read the display-to-coded geometry ratio from the WebM video track.
#[cfg(test)]
pub(super) fn video_pixel_aspect_ratio(bytes: &[u8]) -> Result<(i32, i32), String> {
    let (pixel_width, pixel_height, display_width, display_height) = video_geometry(bytes)?;
    let numerator = display_width
        .checked_mul(pixel_height)
        .ok_or_else(|| "WebM pixel aspect numerator overflows".to_owned())?;
    let denominator = display_height
        .checked_mul(pixel_width)
        .filter(|value| *value != 0)
        .ok_or_else(|| "WebM pixel aspect denominator is zero or overflows".to_owned())?;
    let divisor = greatest_common_divisor(numerator, denominator);
    let numerator = i32::try_from(numerator / divisor)
        .map_err(|_| "WebM pixel aspect numerator does not fit i32".to_owned())?;
    let denominator = i32::try_from(denominator / divisor)
        .map_err(|_| "WebM pixel aspect denominator does not fit i32".to_owned())?;
    Ok((numerator, denominator))
}

#[cfg(test)]
pub(super) fn video_coded_dimensions(bytes: &[u8]) -> Result<(u32, u32), String> {
    let (width, height, _, _) = video_geometry(bytes)?;
    Ok((
        u32::try_from(width).map_err(|_| "WebM PixelWidth does not fit u32".to_owned())?,
        u32::try_from(height).map_err(|_| "WebM PixelHeight does not fit u32".to_owned())?,
    ))
}

#[cfg(test)]
pub(super) fn segment_uses_unknown_size(bytes: &[u8]) -> Result<bool, String> {
    children(bytes, 0..bytes.len())
        .find(|element| element.id == SEGMENT)
        .map(|segment| segment.unknown_size)
        .ok_or_else(|| "WebM has no Segment element".to_owned())
}

#[cfg(test)]
fn video_geometry(bytes: &[u8]) -> Result<(u64, u64, u64, u64), String> {
    let segment = children(bytes, 0..bytes.len())
        .find(|element| element.id == SEGMENT)
        .ok_or_else(|| "WebM has no Segment element".to_owned())?;
    let tracks = children(bytes, segment.data_start..segment.data_end)
        .find(|element| element.id == TRACKS)
        .ok_or_else(|| "WebM Segment has no Tracks element".to_owned())?;
    for entry in children(bytes, tracks.data_start..tracks.data_end)
        .filter(|element| element.id == TRACK_ENTRY)
    {
        let fields = children(bytes, entry.data_start..entry.data_end).collect::<Vec<_>>();
        let is_video = fields
            .iter()
            .find(|field| field.id == TRACK_TYPE)
            .map(|field| unsigned_value(bytes, *field))
            .transpose()?
            == Some(1);
        if !is_video {
            continue;
        }
        let video = fields
            .into_iter()
            .find(|field| field.id == VIDEO)
            .ok_or_else(|| "WebM video TrackEntry has no Video element".to_owned())?;
        let mut pixel_width = None;
        let mut pixel_height = None;
        let mut display_width = None;
        let mut display_height = None;
        for field in children(bytes, video.data_start..video.data_end) {
            match field.id {
                PIXEL_WIDTH => pixel_width = Some(unsigned_value(bytes, field)?),
                PIXEL_HEIGHT => pixel_height = Some(unsigned_value(bytes, field)?),
                DISPLAY_WIDTH => display_width = Some(unsigned_value(bytes, field)?),
                DISPLAY_HEIGHT => display_height = Some(unsigned_value(bytes, field)?),
                _ => {}
            }
        }
        let pixel_width = pixel_width.ok_or_else(|| "WebM Video has no PixelWidth".to_owned())?;
        let pixel_height =
            pixel_height.ok_or_else(|| "WebM Video has no PixelHeight".to_owned())?;
        let display_width = display_width.unwrap_or(pixel_width);
        let display_height = display_height.unwrap_or(pixel_height);
        return Ok((pixel_width, pixel_height, display_width, display_height));
    }
    Err("WebM has no video TrackEntry".to_owned())
}

#[cfg(test)]
fn greatest_common_divisor(mut left: u64, mut right: u64) -> u64 {
    while right != 0 {
        (left, right) = (right, left % right);
    }
    left
}

fn video_track_number(bytes: &[u8], segment: Element) -> Result<u64, String> {
    let tracks = children(bytes, segment.data_start..segment.data_end)
        .find(|element| element.id == TRACKS)
        .ok_or_else(|| "WebM Segment has no Tracks element".to_owned())?;
    for entry in children(bytes, tracks.data_start..tracks.data_end)
        .filter(|element| element.id == TRACK_ENTRY)
    {
        let mut number = None;
        let mut kind = None;
        for field in children(bytes, entry.data_start..entry.data_end) {
            match field.id {
                TRACK_NUMBER => number = Some(unsigned_value(bytes, field)?),
                TRACK_TYPE => kind = Some(unsigned_value(bytes, field)?),
                _ => {}
            }
        }
        if kind == Some(1) {
            return number.ok_or_else(|| "WebM video TrackEntry has no TrackNumber".to_owned());
        }
    }
    Err("WebM has no video TrackEntry".to_owned())
}

fn unsigned_value(bytes: &[u8], element: Element) -> Result<u64, String> {
    let payload = bytes
        .get(element.data_start..element.data_end)
        .ok_or_else(|| "EBML unsigned payload lies outside the file".to_owned())?;
    if payload.is_empty() || payload.len() > 8 {
        return Err(format!(
            "EBML unsigned value has invalid width {}",
            payload.len()
        ));
    }
    Ok(payload
        .iter()
        .fold(0u64, |value, byte| (value << 8) | u64::from(*byte)))
}

fn block_payload(
    bytes: &[u8],
    block: Element,
    video_track: u64,
    group_key: Option<bool>,
) -> Result<Option<PacketPayload>, String> {
    let (track, track_width) = read_vint(bytes, block.data_start, false)
        .ok_or_else(|| "Matroska block has an invalid track-number vint".to_owned())?;
    if track != video_track {
        return Ok(None);
    }
    let flags_offset = block
        .data_start
        .checked_add(track_width + 2)
        .filter(|offset| *offset < block.data_end)
        .ok_or_else(|| "Matroska video block ends inside its header".to_owned())?;
    let flags = bytes[flags_offset];
    if flags & 0x06 != 0 {
        return Err("fixture video block unexpectedly uses Matroska lacing".to_owned());
    }
    let payload_start = flags_offset + 1;
    if payload_start >= block.data_end {
        return Err("Matroska video block has no codec payload".to_owned());
    }
    Ok(Some(PacketPayload {
        range: payload_start..block.data_end,
        key: group_key.unwrap_or(flags & 0x80 != 0),
    }))
}

fn display_dimensions(spec: &VideoSpec) -> Result<Vec<u8>, String> {
    let numerator = u64::try_from(spec.pixel_aspect_ratio.0)
        .map_err(|_| "pixel aspect numerator must be positive".to_owned())?;
    let denominator = u64::try_from(spec.pixel_aspect_ratio.1)
        .map_err(|_| "pixel aspect denominator must be positive".to_owned())?;
    if denominator == 0 {
        return Err("pixel aspect denominator cannot be zero".to_owned());
    }
    let display_width = u64::from(spec.width)
        .checked_mul(numerator)
        .and_then(|width| width.checked_div(denominator))
        .ok_or_else(|| "display width overflow".to_owned())?;
    let mut elements = unsigned_element(&[0x54, 0xb0], display_width)?;
    elements.extend(unsigned_element(&[0x54, 0xba], u64::from(spec.height))?);
    Ok(elements)
}

fn projection(rotation_clockwise: u16) -> Result<Vec<u8>, String> {
    let roll = -(rotation_clockwise as f32);
    let mut pose_roll = vec![0x76, 0x75, 0x84];
    pose_roll.extend(roll.to_be_bytes());
    let size = encode_size(pose_roll.len())?;
    let mut projection = vec![0x76, 0x70];
    projection.extend(size);
    projection.extend(pose_roll);
    Ok(projection)
}

fn unsigned_element(id: &[u8], value: u64) -> Result<Vec<u8>, String> {
    let width = (64 - value.leading_zeros() as usize).max(1).div_ceil(8);
    let mut element = id.to_vec();
    element.extend(encode_size(width)?);
    element.extend(&value.to_be_bytes()[8 - width..]);
    Ok(element)
}

fn encode_size(value: usize) -> Result<Vec<u8>, String> {
    if value <= 126 {
        Ok(vec![0x80 | value as u8])
    } else if value <= 16_382 {
        Ok(vec![0x40 | ((value >> 8) as u8), value as u8])
    } else {
        Err(format!("EBML element size {value} is too large"))
    }
}

#[derive(Clone, Copy)]
struct Element {
    id: u64,
    start: usize,
    size: usize,
    size_start: usize,
    size_len: usize,
    data_start: usize,
    data_end: usize,
    unknown_size: bool,
}

struct VideoLayout {
    segment: Element,
    tracks: Element,
    track_entry: Element,
    video: Element,
}

fn find_video_layout(bytes: &[u8]) -> Option<VideoLayout> {
    let segment = children(bytes, 0..bytes.len()).find(|element| element.id == SEGMENT)?;
    let tracks = children(bytes, segment.data_start..segment.data_end)
        .find(|element| element.id == TRACKS)?;
    for entry in children(bytes, tracks.data_start..tracks.data_end)
        .filter(|element| element.id == TRACK_ENTRY)
    {
        let fields = children(bytes, entry.data_start..entry.data_end).collect::<Vec<_>>();
        let is_video = fields
            .iter()
            .find(|field| field.id == TRACK_TYPE)
            .and_then(|field| unsigned_value(bytes, *field).ok())
            == Some(1);
        if !is_video {
            continue;
        }
        if let Some(video) = fields.into_iter().find(|field| field.id == VIDEO) {
            return Some(VideoLayout {
                segment,
                tracks,
                track_entry: entry,
                video,
            });
        }
    }
    None
}

fn children<'a>(bytes: &'a [u8], range: std::ops::Range<usize>) -> Elements<'a> {
    Elements {
        bytes,
        cursor: range.start,
        end: range.end,
    }
}

struct Elements<'a> {
    bytes: &'a [u8],
    cursor: usize,
    end: usize,
}

impl Iterator for Elements<'_> {
    type Item = Element;

    fn next(&mut self) -> Option<Self::Item> {
        if self.cursor >= self.end {
            return None;
        }
        let start = self.cursor;
        let (id, id_len) = read_vint(self.bytes, start, true)?;
        let size_start = start + id_len;
        let (encoded_size, size_len) = read_vint(self.bytes, size_start, false)?;
        let data_start = start.checked_add(id_len + size_len)?;
        let unknown_size = encoded_size == (1u64 << (size_len * 7)) - 1;
        let data_end = if unknown_size {
            self.end
        } else {
            let size = usize::try_from(encoded_size).ok()?;
            data_start.checked_add(size)?
        };
        if data_end > self.end || data_end > self.bytes.len() {
            self.cursor = self.end;
            return None;
        }
        let size = data_end - data_start;
        self.cursor = data_end;
        Some(Element {
            id,
            start,
            size,
            size_start,
            size_len,
            data_start,
            data_end,
            unknown_size,
        })
    }
}

fn encode_size_width(value: usize, width: usize) -> Result<Vec<u8>, String> {
    if width == 0 || width > 8 {
        return Err(format!("invalid EBML size width {width}"));
    }
    let maximum = (1u128 << (width * 7)) - 2;
    if value as u128 > maximum {
        return Err(format!("EBML size {value} does not fit {width} bytes"));
    }
    let mut encoded = vec![0u8; width];
    let mut remaining = value;
    for byte in encoded.iter_mut().rev() {
        *byte = remaining as u8;
        remaining >>= 8;
    }
    encoded[0] |= 1 << (8 - width);
    Ok(encoded)
}

fn read_vint(bytes: &[u8], offset: usize, keep_marker: bool) -> Option<(u64, usize)> {
    let first = *bytes.get(offset)?;
    let width = first.leading_zeros() as usize + 1;
    if width > 8 || offset.checked_add(width)? > bytes.len() {
        return None;
    }
    let marker = 1u8 << (8 - width);
    let mut value = u64::from(if keep_marker { first } else { first & !marker });
    for byte in &bytes[offset + 1..offset + width] {
        value = (value << 8) | u64::from(*byte);
    }
    Some((value, width))
}

#[cfg(test)]
#[path = "tests/ebml/mod.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/ebml/truncated/mod.rs"]
mod truncated;

#[cfg(test)]
pub(super) use truncated::video_packet_payload as truncated_video_packet_payload;

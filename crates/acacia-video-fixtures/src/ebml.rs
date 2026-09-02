use std::fs;
use std::path::Path;

use crate::spec::VideoSpec;

const SEGMENT: u64 = 0x1853_8067;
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
const VOID: u64 = 0xec;
const CLUSTER: u64 = 0x1f43_b675;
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

/// Error tail naming a muxer that reserved no TrackEntry padding to overwrite.
///
/// Shared with the generator, which turns this one failure into an absent
/// fixture rather than a hard error.
pub(super) const NO_RESERVED_PADDING: &str = "has no reserved Video padding";

/// Replace FFmpeg's reserved TrackEntry padding with standard WebM geometry.
pub(super) fn write_display_geometry(path: &Path, spec: &VideoSpec) -> Result<(), String> {
    if !spec.needs_display_geometry() {
        return Ok(());
    }
    let needs_aspect_ratio = spec.pixel_aspect_ratio != (1, 1);
    let mut bytes = fs::read(path)
        .map_err(|error| format!("read {} for WebM geometry: {error}", path.display()))?;
    let layout = find_video_padding(&bytes)
        .ok_or_else(|| format!("{} {NO_RESERVED_PADDING}", path.display()))?;
    let between = bytes[layout.video.data_end..layout.padding.start].to_vec();
    let available = layout.padding.end - layout.video.data_end - between.len();
    let geometry = if needs_aspect_ratio {
        display_dimensions(spec)?
    } else {
        projection(
            spec.rotation_degrees_clockwise
                .expect("rotation was checked"),
            available,
        )?
    };
    let mut replacement = geometry.clone();
    replacement.extend(between);
    append_void(&mut replacement, layout.padding.end - layout.video.data_end)?;
    bytes[layout.video.data_end..layout.padding.end].copy_from_slice(&replacement);
    let new_video_size = layout
        .video
        .size
        .checked_add(geometry.len())
        .ok_or_else(|| "WebM Video size overflow".to_owned())?;
    let encoded_size = encode_size_width(new_video_size, layout.video.size_len)?;
    bytes[layout.video.size_start..layout.video.data_start].copy_from_slice(&encoded_size);
    fs::write(path, bytes)
        .map_err(|error| format!("write {} WebM geometry: {error}", path.display()))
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
        return Ok((numerator, denominator));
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

fn projection(rotation_clockwise: u16, reserved_len: usize) -> Result<Vec<u8>, String> {
    let roll = -(rotation_clockwise as f32);
    let mut pose_roll = vec![0x76, 0x75];
    if reserved_len == 11 {
        // An EBML size may use more bytes than necessary. The two-byte form
        // makes the Projection exactly fill FFmpeg's eleven reserved bytes.
        pose_roll.extend([0x40, 0x04]);
    } else {
        pose_roll.push(0x84);
    }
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

fn append_void(bytes: &mut Vec<u8>, wanted: usize) -> Result<(), String> {
    if bytes.len() > wanted {
        return Err(format!(
            "WebM geometry needs {} bytes but only {wanted} were reserved",
            bytes.len()
        ));
    }
    let remaining = wanted - bytes.len();
    match remaining {
        0 => Ok(()),
        1 => Err("one reserved WebM byte cannot hold a valid Void element".to_owned()),
        total => {
            let payload = total - 2;
            if payload > 126 {
                return Err("reserved WebM padding is unexpectedly large".to_owned());
            }
            bytes.push(0xec);
            bytes.push(0x80 | payload as u8);
            bytes.resize(wanted, 0);
            Ok(())
        }
    }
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
    size: usize,
    size_start: usize,
    size_len: usize,
    data_start: usize,
    data_end: usize,
    start: usize,
}

impl Element {
    fn range(self) -> std::ops::Range<usize> {
        self.start..self.data_end
    }
}

struct VideoPadding {
    video: Element,
    padding: std::ops::Range<usize>,
}

fn find_video_padding(bytes: &[u8]) -> Option<VideoPadding> {
    let segment = children(bytes, 0..bytes.len()).find(|element| element.id == SEGMENT)?;
    let tracks = children(bytes, segment.data_start..segment.data_end)
        .find(|element| element.id == TRACKS)?;
    for entry in children(bytes, tracks.data_start..tracks.data_end)
        .filter(|element| element.id == TRACK_ENTRY)
    {
        let mut video = None;
        for field in children(bytes, entry.data_start..entry.data_end) {
            if field.id == VIDEO {
                video = Some(field);
            } else if field.id == VOID {
                if let Some(video) = video {
                    return Some(VideoPadding {
                        video,
                        padding: field.range(),
                    });
                }
            }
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
        let data_end = if encoded_size == (1u64 << (size_len * 7)) - 1 {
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
            size,
            size_start,
            size_len,
            data_start,
            data_end,
            start,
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

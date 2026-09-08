use std::ops::Range;

const EBML: u64 = 0x1a45_dfa3;
const SEGMENT: u64 = 0x1853_8067;
const INFO: u64 = 0x1549_a966;
const TRACKS: u64 = 0x1654_ae6b;
const TRACK_ENTRY: u64 = 0xae;
const TRACK_NUMBER: u64 = 0xd7;
const TRACK_TYPE: u64 = 0x83;
const VIDEO: u64 = 0xe0;
const AUDIO: u64 = 0xe1;
const CHANNELS: u64 = 0x9f;
const TAGS: u64 = 0x1254_c367;
const CLUSTER: u64 = 0x1f43_b675;
const TIMECODE: u64 = 0xe7;
const SIMPLE_BLOCK: u64 = 0xa3;
const BLOCK_GROUP: u64 = 0xa0;
const BLOCK: u64 = 0xa1;

#[derive(Clone, Copy)]
pub(super) enum TimestampMutation {
    Duplicate,
    NonMonotonic,
    OutOfRange,
}

#[derive(Clone, Copy)]
struct Element {
    id: u64,
    start: usize,
    data_start: usize,
    data_end: usize,
}

pub(super) fn hostile_dimensions(source: &[u8]) -> Vec<u8> {
    let mut bytes = source.to_vec();
    let segment = root(&bytes, SEGMENT);
    let tracks = child(&bytes, segment, TRACKS);
    let entry = track(&bytes, tracks, 1);
    let video = child(&bytes, entry, VIDEO);
    let replacement = [
        0xb0, 0x84, 0x00, 0x00, 0x27, 0x10, 0xba, 0x84, 0x00, 0x00, 0x27, 0x10, 0xec, 0x8b, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    ];
    assert_eq!(
        video.data_end - video.data_start,
        replacement.len(),
        "fixture Video payload changed"
    );
    bytes[video.data_start..video.data_end].copy_from_slice(&replacement);
    bytes
}

pub(super) fn hostile_audio_channels(source: &[u8], channels: u8) -> Vec<u8> {
    let mut bytes = source.to_vec();
    let segment = root(&bytes, SEGMENT);
    let tracks = child(&bytes, segment, TRACKS);
    let entry = track(&bytes, tracks, 2);
    let audio = child(&bytes, entry, AUDIO);
    let channel_field = child(&bytes, audio, CHANNELS);
    assert_eq!(
        channel_field.data_end - channel_field.data_start,
        1,
        "fixture channel count stopped fitting one byte"
    );
    bytes[channel_field.data_start] = channels;
    bytes
}

pub(super) fn claimed_tracks(source: &[u8], count: usize) -> Vec<u8> {
    assert!(count <= u8::MAX as usize, "test track numbers fit one byte");
    let segment = root(source, SEGMENT);
    let info = child(source, segment, INFO);
    let tracks = child(source, segment, TRACKS);
    let tags = child(source, segment, TAGS);
    let cluster = child(source, segment, CLUSTER);
    let template = track(source, tracks, 1);

    let mut entries = Vec::new();
    for number in 1..=count {
        let mut entry = source[template.start..template.data_end].to_vec();
        let parsed = element(&entry, 0, entry.len()).expect("copied TrackEntry parses");
        let track_number = child(&entry, parsed, TRACK_NUMBER);
        assert_eq!(track_number.data_end - track_number.data_start, 1);
        entry[track_number.data_start] = u8::try_from(number).expect("track number fits");
        entries.extend(entry);
    }

    let ebml = root(source, EBML);
    let mut output = source[ebml.start..ebml.data_end].to_vec();
    output.extend([0x18, 0x53, 0x80, 0x67, 0xff]);
    output.extend_from_slice(&source[info.start..info.data_end]);
    append_element(&mut output, &[0x16, 0x54, 0xae, 0x6b], &entries);
    output.extend_from_slice(&source[tags.start..tags.data_end]);
    output.extend_from_slice(&source[cluster.start..]);
    output
}

pub(super) fn truncate_mid_header(source: &[u8]) -> Vec<u8> {
    let segment = root(source, SEGMENT);
    let tracks = child(source, segment, TRACKS);
    let entry = track(source, tracks, 1);
    let video = child(source, entry, VIDEO);
    source[..video.data_start + 1].to_vec()
}

pub(super) fn hostile_timestamp(source: &[u8], mutation: TimestampMutation) -> Vec<u8> {
    let mut bytes = source.to_vec();
    let blocks = timed_blocks(&bytes);
    assert!(blocks.len() >= 2, "timestamp fixture carries two blocks");
    let first = blocks[0];
    let second = blocks[1];
    let wanted = match mutation {
        TimestampMutation::Duplicate => first.absolute,
        TimestampMutation::NonMonotonic => first.absolute - 1,
        TimestampMutation::OutOfRange => second.cluster + i64::from(i16::MAX),
    };
    let relative = i16::try_from(wanted - second.cluster).expect("hostile block time fits i16");
    bytes[second.offset..second.offset + 2].copy_from_slice(&relative.to_be_bytes());
    bytes
}

#[derive(Clone, Copy)]
struct TimedBlock {
    absolute: i64,
    cluster: i64,
    offset: usize,
}

fn timed_blocks(bytes: &[u8]) -> Vec<TimedBlock> {
    let segment = root(bytes, SEGMENT);
    let mut blocks = Vec::new();
    for cluster in children(bytes, segment).filter(|element| element.id == CLUSTER) {
        let cluster_time = children(bytes, cluster)
            .find(|element| element.id == TIMECODE)
            .map(|element| i64::try_from(read_uint(bytes, element)).expect("timecode fits i64"))
            .unwrap_or(0);
        for element in children(bytes, cluster) {
            match element.id {
                SIMPLE_BLOCK => push_block(bytes, element, cluster_time, &mut blocks),
                BLOCK_GROUP => {
                    for block in children(bytes, element).filter(|child| child.id == BLOCK) {
                        push_block(bytes, block, cluster_time, &mut blocks);
                    }
                }
                _ => {}
            }
        }
    }
    blocks
}

fn push_block(bytes: &[u8], block: Element, cluster: i64, output: &mut Vec<TimedBlock>) {
    let (_, track_width) = variable_integer(bytes, block.data_start, 8, true)
        .expect("block track number is a variable integer");
    let offset = block.data_start + track_width;
    let relative = i64::from(i16::from_be_bytes([bytes[offset], bytes[offset + 1]]));
    output.push(TimedBlock {
        absolute: cluster + relative,
        cluster,
        offset,
    });
}

fn root(bytes: &[u8], id: u64) -> Element {
    children_in(bytes, 0..bytes.len())
        .find(|element| element.id == id)
        .unwrap_or_else(|| panic!("fixture has element {id:#x}"))
}

fn child(bytes: &[u8], parent: Element, id: u64) -> Element {
    children(bytes, parent)
        .find(|element| element.id == id)
        .unwrap_or_else(|| panic!("element {:#x} has child {id:#x}", parent.id))
}

fn track(bytes: &[u8], tracks: Element, kind: u64) -> Element {
    children(bytes, tracks)
        .filter(|element| element.id == TRACK_ENTRY)
        .find(|entry| {
            children(bytes, *entry)
                .find(|field| field.id == TRACK_TYPE)
                .is_some_and(|field| read_uint(bytes, field) == kind)
        })
        .unwrap_or_else(|| panic!("fixture has track type {kind}"))
}

fn children(bytes: &[u8], parent: Element) -> impl Iterator<Item = Element> + '_ {
    children_in(bytes, parent.data_start..parent.data_end)
}

fn children_in(bytes: &[u8], range: Range<usize>) -> impl Iterator<Item = Element> + '_ {
    let mut cursor = range.start;
    std::iter::from_fn(move || {
        if cursor >= range.end {
            return None;
        }
        let element = element(bytes, cursor, range.end)?;
        cursor = element.data_end;
        Some(element)
    })
}

fn element(bytes: &[u8], offset: usize, parent_end: usize) -> Option<Element> {
    let (id, id_width) = variable_integer(bytes, offset, 4, false)?;
    let (size, size_width) = variable_integer(bytes, offset + id_width, 8, true)?;
    let data_start = offset.checked_add(id_width)?.checked_add(size_width)?;
    let data_end = data_start.checked_add(usize::try_from(size).ok()?)?;
    (data_end <= parent_end).then_some(Element {
        id,
        start: offset,
        data_start,
        data_end,
    })
}

fn variable_integer(
    bytes: &[u8],
    offset: usize,
    max_width: usize,
    strip_marker: bool,
) -> Option<(u64, usize)> {
    let first = *bytes.get(offset)?;
    let width = first.leading_zeros() as usize + 1;
    if width > max_width || offset.checked_add(width)? > bytes.len() {
        return None;
    }
    let marker = 1u8 << (8 - width);
    let mut value = if strip_marker { first & !marker } else { first } as u64;
    for byte in &bytes[offset + 1..offset + width] {
        value = (value << 8) | u64::from(*byte);
    }
    Some((value, width))
}

fn read_uint(bytes: &[u8], element: Element) -> u64 {
    bytes[element.data_start..element.data_end]
        .iter()
        .fold(0, |value, byte| (value << 8) | u64::from(*byte))
}

fn append_element(output: &mut Vec<u8>, id: &[u8], payload: &[u8]) {
    output.extend_from_slice(id);
    output.extend(encode_size(payload.len()));
    output.extend_from_slice(payload);
}

fn encode_size(value: usize) -> Vec<u8> {
    if value <= 126 {
        vec![0x80 | value as u8]
    } else if value <= 16_382 {
        vec![0x40 | ((value >> 8) as u8), value as u8]
    } else {
        panic!("test element payload is too large: {value}");
    }
}

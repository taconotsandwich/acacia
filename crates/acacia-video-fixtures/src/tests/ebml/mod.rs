use super::*;
use crate::spec::{BitDepth, ColorPrimaries, ColorRange, Prediction};

const PROJECTION: u64 = 0x7670;
const PROJECTION_POSE_ROLL: u64 = 0x7675;

#[test]
fn geometry_insertion_does_not_need_muxer_padding() {
    let seek_head = element(&[0x11, 0x4d, 0x9b, 0x74], vec![0; 12]);
    let seek_head_len = seek_head.len();
    let video = element(
        &[0xe0],
        [unsigned_element(&[0xb0], 64), unsigned_element(&[0xba], 64)]
            .into_iter()
            .collect::<Result<Vec<_>, _>>()
            .expect("encode dimensions")
            .concat(),
    );
    let track_entry = element(
        &[0xae],
        [vec![0xd7, 0x81, 0x01], vec![0x83, 0x81, 0x01], video].concat(),
    );
    let tracks = element(&[0x16, 0x54, 0xae, 0x6b], track_entry);
    let mut bytes = vec![0x18, 0x53, 0x80, 0x67, 0xff];
    bytes.extend(seek_head);
    bytes.extend(tracks);
    assert!(!bytes.contains(&0xec), "synthetic WebM unexpectedly has Void padding");
    let spec = VideoSpec {
        width: 64,
        height: 64,
        frames: Vec::new(),
        gop: 1,
        bit_depth: BitDepth::Eight,
        range: ColorRange::Limited,
        primaries: ColorPrimaries::Bt709,
        pixel_aspect_ratio: (2, 1),
        rotation_degrees_clockwise: Some(90),
        prediction: Prediction::LowDelay,
        dynamic_resize: None,
    };

    insert_display_geometry(&mut bytes, &spec).expect("insert geometry without padding");

    assert_eq!(video_pixel_aspect_ratio(&bytes), Ok((2, 1)));
    let segment = children(&bytes, 0..bytes.len())
        .find(|element| element.id == SEGMENT)
        .expect("find Segment");
    let rewritten_index = children(&bytes, segment.data_start..segment.data_end)
        .next()
        .expect("find rewritten index element");
    assert_eq!(rewritten_index.id, VOID);
    assert_eq!(rewritten_index.data_end - rewritten_index.start, seek_head_len);
    assert!(
        children(&bytes, segment.data_start..segment.data_end).all(|element| element.id != SEEK_HEAD),
        "geometry insertion left stale SeekHead offsets"
    );
    let layout = find_video_layout(&bytes).expect("find rewritten video");
    let projection = children(&bytes, layout.video.data_start..layout.video.data_end)
        .find(|element| element.id == PROJECTION)
        .expect("Video contains Projection");
    let pose_roll = children(&bytes, projection.data_start..projection.data_end)
        .find(|element| element.id == PROJECTION_POSE_ROLL)
        .expect("Projection contains PoseRoll");
    let roll = f32::from_be_bytes(
        bytes[pose_roll.data_start..pose_roll.data_end]
            .try_into()
            .expect("PoseRoll is a float"),
    );
    assert_eq!(roll, -90.0);
}

fn element(id: &[u8], payload: Vec<u8>) -> Vec<u8> {
    let mut bytes = id.to_vec();
    bytes.extend(encode_size(payload.len()).expect("encode element size"));
    bytes.extend(payload);
    bytes
}

#[test]
fn video_packet_payloads_reads_block_group_blocks() {
    let track_entry = element(&[0xae], [vec![0xd7, 0x81, 0x01], vec![0x83, 0x81, 0x01]].concat());
    let tracks = element(&[0x16, 0x54, 0xae, 0x6b], track_entry);
    let block = element(&[0xa1], vec![0x81, 0x00, 0x00, 0x00, 0xaa, 0xbb]);
    let reference = element(&[0xfb], vec![0x00]);
    let group_delta = element(&[0xa0], [reference, block.clone()].concat());
    let group_key = element(&[0xa0], block);
    let cluster = element(&[0x1f, 0x43, 0xb6, 0x75], [group_delta, group_key].concat());
    let mut bytes = vec![0x18, 0x53, 0x80, 0x67, 0xff];
    bytes.extend(tracks);
    bytes.extend(cluster);

    let payloads = video_packet_payloads(&bytes).expect("read BlockGroup payloads");
    assert_eq!(payloads.len(), 2);
    assert!(!payloads[0].key);
    assert_eq!(&bytes[payloads[0].range.clone()], &[0xaa, 0xbb]);
    assert!(payloads[1].key);
    assert_eq!(&bytes[payloads[1].range.clone()], &[0xaa, 0xbb]);
}

#[test]
fn find_video_layout_matches_track_type_element() {
    let video = element(&[0xe0], vec![0xb0, 0x81, 0x40, 0xba, 0x81, 0x40]);
    let track_entry = element(
        &[0xae],
        [vec![0xd7, 0x81, 0x02], vec![0x83, 0x81, 0x01], video].concat(),
    );
    let tracks = element(&[0x16, 0x54, 0xae, 0x6b], track_entry);
    let mut bytes = vec![0x18, 0x53, 0x80, 0x67, 0xff];
    bytes.extend(tracks);

    assert!(find_video_layout(&bytes).is_some());
}

#[test]
fn read_vint_accepts_exact_buffer_end() {
    assert_eq!(read_vint(&[0x85], 0, false), Some((5, 1)));
    assert_eq!(read_vint(&[0x40, 0x09], 0, false), Some((9, 2)));
    assert_eq!(read_vint(&[0x40], 0, false), None);
}

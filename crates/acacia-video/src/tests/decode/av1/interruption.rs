use super::*;
use crate::source::MemorySource;

const REORDERED: &[u8] = include_bytes!("../../../decode/fixtures/reordered_presentation.webm");

fn frame_units(mut bytes: &[u8]) -> usize {
    let mut frames = 0;
    while !bytes.is_empty() {
        let (kind, rest) = next_obu(bytes).unwrap();
        frames += usize::from(matches!(kind, 3 | 6));
        bytes = rest;
    }
    frames
}

fn open() -> Av1Decoder {
    Av1Decoder::open(MemorySource::new(REORDERED), DecodeThreads::new(1)).unwrap()
}

#[test]
fn interruption_between_hidden_frames_preserves_seek_and_visible_output() {
    let mut decoder = open();
    let mut boundary = None;
    for _ in 0..64 {
        decoder.feed().unwrap();
        if let Some(packet) = &decoder.packet {
            let offset = decoder.packet_offset;
            if frame_units(&packet.data[..offset]) > 0 && frame_units(&packet.data[offset..]) > 0 {
                boundary = Some(offset);
                break;
            }
        }
        decoder.take_picture().unwrap();
    }
    let offset = boundary.expect("yield between coded frames inside one container packet");
    decoder.interrupt.interrupt();
    assert!(matches!(decoder.next_frame(), Err(VideoError::Interrupted)));
    assert_eq!(
        decoder.packet_offset, offset,
        "interruption decoded more input"
    );

    decoder.seek(0.0).unwrap();
    assert!(decoder.packet.is_none(), "seek retained old packet bytes");
    let mut reference = open();
    let mut pictures = 0;
    loop {
        let expected = reference.next_frame().unwrap();
        let actual = decoder.next_frame().unwrap();
        let (Some(expected), Some(actual)) = (&expected, &actual) else {
            assert!(expected.is_none() && actual.is_none());
            break;
        };
        assert_eq!(actual.pts, expected.pts);
        assert_eq!(actual.duration, expected.duration);
        let FramePayload::Yuv420Planar(actual) = &actual.payload;
        let FramePayload::Yuv420Planar(expected) = &expected.payload;
        assert_eq!(actual.y, expected.y);
        assert_eq!(actual.u, expected.u);
        assert_eq!(actual.v, expected.v);
        pictures += 1;
    }
    assert!(pictures > 1, "fixture must exercise reordered playback");
}

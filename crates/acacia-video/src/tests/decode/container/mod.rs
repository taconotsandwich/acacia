use super::*;
use crate::source::MemorySource;

const LONG_GOP: &[u8] = include_bytes!("../../../decode/fixtures/long_gop.webm");

#[test]
fn random_access_at_or_before_returns_later_keyframe() {
    let mut demuxer = Demuxer::open(MemorySource::new(LONG_GOP), Arc::default()).expect("long_gop demuxes");
    while demuxer.next_video_packet().expect("packet reads").is_some() {}
    let later = demuxer
        .random_access
        .iter()
        .copied()
        .find(|pts| *pts > 0.0)
        .expect("long_gop contains a keyframe after 0s");
    assert_eq!(demuxer.random_access_at_or_before(later + 0.1), later);
}

#[test]
fn seek_reader_repositions_stream_and_refuses_non_finite_targets() {
    let mut demuxer = Demuxer::open(MemorySource::new(LONG_GOP), Arc::default()).expect("long_gop demuxes");
    demuxer.seek_reader(0.99).expect("seek_reader positions within stream");
    let packet = demuxer
        .next_video_packet()
        .expect("packet after seek_reader reads")
        .expect("seek_reader leaves a packet to read");
    assert!(
        packet.pts.is_some_and(|pts| pts > 0.0),
        "seek_reader did not advance past the start: pts={:?}",
        packet.pts
    );

    assert!(
        demuxer.seek_reader(f64::INFINITY).is_err(),
        "non-finite seek targets must be refused"
    );
}

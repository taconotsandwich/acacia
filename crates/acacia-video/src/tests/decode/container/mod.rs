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

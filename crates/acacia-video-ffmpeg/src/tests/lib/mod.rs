use super::*;

use acacia_video::{VideoAudioCodec, VideoCodec, VideoContainer};

/// The canonical profile, which the engine's own backend also decodes -- so
/// these tests say that FFmpeg agrees rather than that it is needed.
///
/// Both fixtures are read out of `acacia-video`'s tree rather than copied here.
/// The point of a second decoder reading them is that it is the same bytes:
/// a copy that drifted would still pass, and would be saying nothing.
pub(crate) const WEBM: &[u8] =
    include_bytes!("../../../../acacia-video/src/decode/fixtures/tiny_av1_opus.webm");
/// AAC in MP4, which no engine backend decodes. This is the shape of file the
/// editor exists to look at.
pub(crate) const MP4: &[u8] =
    include_bytes!("../../../../acacia-video/src/decode/fixtures/tiny_av1_aac.mp4");

#[test]
fn a_probe_reports_the_container_without_decoding_it() {
    let metadata = probe(WEBM).expect("probe succeeds");
    assert_eq!((metadata.width, metadata.height), (64, 64));
    assert_eq!(metadata.codec, VideoCodec::Av1);
    assert_eq!(metadata.container, VideoContainer::WebM);
    let audio = metadata.audio.expect("audio metadata");
    assert_eq!(audio.codec, VideoAudioCodec::Opus);
    assert_eq!(audio.sample_rate, 48_000);
}

/// The importer's question: not "what does this claim to be?" but "does every
/// packet in it actually decode?".
#[test]
fn validation_decodes_the_whole_source_and_still_reports_its_metadata() {
    let metadata = validate(MP4).expect("every packet decodes");
    assert_eq!((metadata.width, metadata.height), (64, 64));
    assert_eq!(metadata.frame_count, Some(6));
}

#[test]
fn a_poster_frame_is_the_first_frame() {
    let frame = poster_frame_from_bytes(WEBM).expect("first frame decodes");
    assert_eq!((frame.width, frame.height), (64, 64));
    assert!(frame.pts < 0.05, "first frame near t=0, got {}", frame.pts);
}

/// Every path variant reads the file where it lies, so it has to reach the
/// same answer as the byte variant rather than a nearly-identical one.
#[test]
fn the_path_variants_answer_exactly_as_the_byte_variants_do() {
    let dir = std::env::temp_dir().join(format!(
        "acacia-video-ffmpeg-{}",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let file = dir.join("clip.webm");
    std::fs::write(&file, WEBM).expect("write fixture");

    let from_bytes = probe(WEBM).expect("probe bytes");
    let from_path = probe_path(&file).expect("probe path");
    assert_eq!(
        (from_path.width, from_path.height),
        (from_bytes.width, from_bytes.height)
    );
    assert_eq!(from_path.codec, from_bytes.codec);
    assert_eq!(from_path.container, from_bytes.container);

    assert_eq!(
        validate_path(&file).expect("validate path").frame_count,
        validate(WEBM).expect("validate bytes").frame_count
    );
    assert_eq!(
        poster_frame_from_path(&file).expect("poster path").pts,
        poster_frame_from_bytes(WEBM).expect("poster bytes").pts
    );

    std::fs::remove_dir_all(&dir).ok();
}

/// An empty source reaches FFmpeg as a container it cannot identify, which it
/// reports in terms nobody outside a codec can read. Both kinds of source get
/// the engine's own answer instead, and the same one as each other.
#[test]
fn an_empty_source_is_refused_by_name_however_it_arrives() {
    let dir = std::env::temp_dir().join(format!(
        "acacia-video-ffmpeg-empty-{}",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let file = dir.join("empty.webm");
    std::fs::write(&file, b"").expect("write empty file");

    for message in [
        probe(b"").unwrap_err().to_string(),
        validate(b"").unwrap_err().to_string(),
        poster_frame_from_bytes(b"").unwrap_err().to_string(),
        probe_path(&file).unwrap_err().to_string(),
        validate_path(&file).unwrap_err().to_string(),
        poster_frame_from_path(&file).unwrap_err().to_string(),
    ] {
        assert!(message.contains("video has no frames"), "{message}");
    }

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn something_that_is_not_a_container_at_all_is_refused() {
    assert!(probe(b"definitely not a video").is_err());
}

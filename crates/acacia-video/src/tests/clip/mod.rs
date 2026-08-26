use super::*;
use crate::format::{VideoAudioCodec, VideoCodec, VideoContainer};
use acacia_core::AssetId;

const WEBM: &[u8] = include_bytes!("../../decode/fixtures/tiny_av1_opus.webm");

#[test]
fn loader_keeps_video_compressed_and_probes_metadata() {
    let loader = VideoClipLoader;
    let mut context = LoadContext::new(AssetId::new());
    let clip = loader.load(WEBM, &mut context).expect("webm loads");

    assert_eq!((clip.width, clip.height), (64, 64));
    assert_eq!(clip.codec, VideoCodec::Av1);
    assert_eq!(clip.container, VideoContainer::WebM);
    assert!(clip.duration > 0.0);
    #[cfg(feature = "audio")]
    assert!(clip.audio.is_some());
    #[cfg(not(feature = "audio"))]
    assert!(clip.audio.is_none());
    assert_eq!(
        clip.audio_metadata
            .as_ref()
            .map(|audio| audio.codec.clone()),
        Some(VideoAudioCodec::Opus)
    );

    let poster = clip.poster_frame().expect("poster decodes on demand");
    assert_eq!((poster.width, poster.height), (64, 64));
}

#[test]
fn loader_rejects_unknown_and_legacy_avid_data() {
    let loader = VideoClipLoader;
    let mut context = LoadContext::new(AssetId::new());
    assert!(loader
        .load(b"definitely not a video", &mut context)
        .is_err());

    let mut context = LoadContext::new(AssetId::new());
    assert!(loader.load(b"AVID\x01\0\0\0legacy", &mut context).is_err());
}

#[test]
fn loader_lists_supported_container_extensions() {
    assert_eq!(VideoClipLoader.extensions(), VIDEO_LOADER_EXTENSIONS);
}

#[test]
fn lightweight_probe_validates_video_and_reports_audio_metadata() {
    let metadata = VideoClip::probe(WEBM).expect("probe succeeds");
    assert_eq!((metadata.width, metadata.height), (64, 64));
    let audio = metadata.audio.expect("audio metadata");
    assert_eq!(audio.codec, VideoAudioCodec::Opus);
    assert_eq!(audio.sample_rate, 48_000);
}

#[test]
fn a_clip_exposes_its_bytes_without_naming_a_backend() {
    // The clip is opened from memory, so the source it publishes must be the
    // bytes themselves rather than the temporary file FFmpeg happens to need.
    let clip = VideoClip::from_bytes(WEBM).expect("load fixture");
    let source = clip.source();
    assert_eq!(source.size(), WEBM.len() as u64);
    assert_eq!(
        source.path(),
        None,
        "a memory source has no path of its own"
    );

    let mut head = [0u8; 8];
    let count = source.read_at(0, &mut head).expect("read");
    assert_eq!(&head[..count], &WEBM[..count]);
}

#[test]
fn every_surface_over_one_clip_shares_a_single_spooled_file() {
    // FFmpeg opens paths, so a memory-backed clip has to spool one. Doing it
    // per surface would rewrite the whole container for each `<video>` on the
    // page; the clip derives it once.
    let clip = VideoClip::from_bytes(WEBM).expect("load fixture");
    let spooled = |clip: &VideoClip| clip.decode_source.clone();
    let first = spooled(&clip);
    let _decoders: Vec<_> = (0..4).map(|_| clip.open_decoder().expect("open")).collect();
    assert!(
        Arc::ptr_eq(&first, &spooled(&clip)),
        "opening decoders must not re-spool the container"
    );
}

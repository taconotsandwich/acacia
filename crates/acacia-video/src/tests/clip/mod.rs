use super::*;
use acacia_core::AssetId;

const WEBM: &[u8] = include_bytes!("../../decode/fixtures/tiny_av1_opus.webm");

#[test]
fn loader_keeps_video_compressed_and_probes_metadata() {
    let loader = VideoClipLoader;
    let mut context = LoadContext::new(AssetId::new());
    let clip = loader.load(WEBM, &mut context).expect("webm loads");

    assert_eq!((clip.width, clip.height), (64, 64));
    assert_eq!(clip.codec, "av1");
    assert!(clip.container.contains("webm"));
    assert!(clip.duration > 0.0);
    #[cfg(feature = "audio")]
    assert!(clip.audio.is_some());
    #[cfg(not(feature = "audio"))]
    assert!(clip.audio.is_none());
    assert_eq!(
        clip.audio_metadata
            .as_ref()
            .map(|audio| audio.codec.as_str()),
        Some("opus")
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
    assert_eq!(audio.codec, "opus");
    assert_eq!(audio.sample_rate, 48_000);
}

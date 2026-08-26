use super::*;
use crate::decode::registry::BackendId;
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
    //
    // Going through the registry is where this is easy to lose: it hands the
    // backend a plain `VideoSource`, and a backend that spooled whatever it
    // was given would copy the container again per surface. Asserting on the
    // path rather than on the `Arc` is what catches that -- the clip's field
    // never changes either way.
    let clip = VideoClip::from_bytes(WEBM).expect("load fixture");
    let spooled_path = clip
        .decode_source
        .path()
        .expect("a memory-backed clip spools a file")
        .to_path_buf();
    let _decoders: Vec<_> = (0..4).map(|_| clip.open_decoder().expect("open")).collect();

    let reopened = crate::decode::ffmpeg::FfmpegSource::new(clip.decode_source.clone())
        .expect("reopening the clip's source");
    assert_eq!(
        reopened.path(),
        Some(spooled_path.as_path()),
        "opening decoders must not re-spool the container"
    );
    assert!(
        spooled_path.exists(),
        "the one spooled file outlives every decoder opened over it"
    );
}

#[test]
fn a_clip_reports_which_backend_decodes_it() {
    // Per device, not per build, so it cannot be inferred from the target and
    // has to be carried with the stream.
    let clip = VideoClip::from_bytes(WEBM).expect("load fixture");
    let (_, selection) = clip.open_decoder().expect("a backend accepts the fixture");
    assert_eq!(selection.chosen, BackendId::Av1Software);
    assert!(
        selection.declined.is_empty(),
        "the canonical profile is what the software decoder is for: {selection}"
    );
}

/// The canonical profile is one codec pair wide, and the software backend
/// covers both halves of it -- so a clip with a soundtrack stays there.
#[test]
fn a_clip_with_the_canonical_soundtrack_stays_on_the_software_backend() {
    let clip = VideoClip::from_bytes(WEBM).expect("load fixture");
    let (_, selection) = open_with_audio(&clip, VideoAudioCodec::Opus);
    assert_eq!(selection.chosen, BackendId::Av1Software);
}

/// The decline has to be visible rather than being expressed by the request
/// simply landing further down the list, because "why is this machine on
/// FFmpeg?" is answerable only from the reasons the backends ahead of it gave.
#[test]
fn a_clip_with_a_foreign_soundtrack_falls_past_the_software_backend() {
    use crate::decode::registry::{DeclineReason, Unsupported};

    let clip = VideoClip::from_bytes(WEBM).expect("load fixture");
    // The container's own audio is Opus; what the request names is what the
    // backends answer about, and this asks for one the Rust path cannot decode.
    let (_, selection) = open_with_audio(&clip, VideoAudioCodec::Aac);

    assert_eq!(selection.chosen, BackendId::Ffmpeg);
    let declined = selection
        .declined
        .iter()
        .find(|declined| declined.backend == BackendId::Av1Software)
        .expect("the software backend states why it passed");
    assert!(
        matches!(
            declined.reason,
            DeclineReason::Probe(Unsupported::AudioCodec(_))
        ),
        "expected an audio-codec decline, got {declined}"
    );
}

/// Open `clip` through the whole registry asking for `audio`, which is what
/// decides between the backends rather than the clip's own metadata.
fn open_with_audio(
    clip: &VideoClip,
    audio: VideoAudioCodec,
) -> (
    Box<dyn crate::decode::VideoDecoder>,
    crate::decode::registry::Selection,
) {
    use crate::decode::registry::{DecodeOptions, DecodeRequest};

    let request = DecodeRequest::new(
        clip.codec.clone(),
        clip.container.clone(),
        clip.width,
        clip.height,
    )
    .with_audio(Some(audio));
    crate::decode::default_registry()
        .expect("the default registry builds")
        .open(
            &request,
            clip.decode_source.clone(),
            DecodeOptions {
                decode_audio: true,
                ..DecodeOptions::default()
            },
        )
        .expect("a backend accepts the fixture")
}

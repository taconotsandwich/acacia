use super::*;
use crate::decode::budget::DecodeThreads;
use crate::decode::registry::BackendId;
use crate::format::{VideoAudioCodec, VideoCodec, VideoContainer};
use acacia_core::AssetId;

const WEBM: &[u8] = include_bytes!("../../decode/fixtures/stereo_audio.webm");

#[test]
fn loader_keeps_video_compressed_and_probes_metadata() {
    let loader = VideoClipLoader;
    let mut context = LoadContext::new(AssetId::new());
    let clip = loader.load(WEBM, &mut context).expect("webm loads");

    assert_eq!((clip.width, clip.height), (64, 64));
    assert_eq!(clip.codec, VideoCodec::Av1);
    assert_eq!(clip.container, VideoContainer::WebM);
    assert!(clip.duration > 0.0);
    assert!(clip.audio().is_some());
    assert_eq!(
        clip.audio().map(|audio| audio.codec.clone()),
        Some(VideoAudioCodec::Opus)
    );

    let poster = clip.poster_frame().expect("poster decodes on demand");
    assert_eq!((poster.width, poster.height), (64, 64));
}

#[test]
fn long_declared_duration_allocation_measurement() {
    use crate::test_allocation::measure_allocated_bytes;

    const MAX_CLIP_LOAD_ALLOCATIONS: u64 = 2 * 1024 * 1024;
    const MAX_DURATION_ALLOCATION_GROWTH: u64 = 256 * 1024;
    let duration_offset = duration_payload_offset(WEBM);
    let mut long = WEBM.to_vec();
    long[duration_offset..duration_offset + std::mem::size_of::<f64>()]
        .copy_from_slice(&600_000_f64.to_be_bytes());

    let (short, short_bytes) = measure_allocated_bytes(|| VideoClip::from_bytes(WEBM));
    let (long, long_bytes) = measure_allocated_bytes(|| VideoClip::from_bytes(&long));
    let short = short.unwrap_or_else(|error| panic!("short fixture loads: {error}"));
    let long = long.unwrap_or_else(|error| panic!("long-duration fixture loads: {error}"));
    assert!(short.duration < 1.0, "the baseline fixture stays short");
    assert!(
        (long.duration - 600.0).abs() < 1e-6,
        "the measured fixture must declare ten minutes, got {} seconds",
        long.duration
    );
    println!("short declared duration allocated {short_bytes} bytes");
    println!("ten-minute declared duration allocated {long_bytes} bytes");
    assert!(
        long_bytes <= MAX_CLIP_LOAD_ALLOCATIONS,
        "clip load allocated {long_bytes} bytes, over the fixed {MAX_CLIP_LOAD_ALLOCATIONS}-byte bound"
    );
    assert!(
        long_bytes <= short_bytes.saturating_add(MAX_DURATION_ALLOCATION_GROWTH),
        "changing only the declared duration grew allocation traffic from {short_bytes} to {long_bytes} bytes"
    );
}

/// Byte offset of the eight-byte WebM `Duration` payload in `bytes`.
///
/// The fixture is regenerated from its spec rather than hand-written, so the
/// muxer decides where its header elements land. Finding the element is what
/// keeps this measurement pointed at the declared duration instead of at
/// whatever happens to sit at a remembered offset.
fn duration_payload_offset(bytes: &[u8]) -> usize {
    const DURATION_ID: [u8; 2] = [0x44, 0x89];
    const EIGHT_BYTE_SIZE: u8 = 0x88;

    bytes
        .windows(3)
        .position(|window| window[..2] == DURATION_ID && window[2] == EIGHT_BYTE_SIZE)
        .map(|start| start + 3)
        .expect("the fixture declares an eight-byte Duration")
}

#[test]
fn loader_rejects_unknown_and_legacy_avid_data() {
    let loader = VideoClipLoader;
    let mut context = LoadContext::new(AssetId::new());
    assert!(
        loader
            .load(b"definitely not a video", &mut context)
            .is_err()
    );

    let mut context = LoadContext::new(AssetId::new());
    assert!(loader.load(b"AVID\x01\0\0\0legacy", &mut context).is_err());
}

#[test]
fn loader_lists_supported_container_extensions() {
    assert_eq!(VideoClipLoader.extensions(), VIDEO_LOADER_EXTENSIONS);
}

/// The list is a claim about what a player can open, so it is checked against
/// the backend that would have to open it rather than kept in step by hand.
#[test]
fn every_loader_extension_names_a_container_a_backend_demuxes() {
    use crate::decode::av1::Av1Backend;
    use crate::decode::registry::{DecodeBackend, DecodeRequest};

    let request = |extension: &str| {
        DecodeRequest::new(
            VideoCodec::Av1,
            VideoContainer::from_backend_name(extension),
            64,
            64,
        )
    };
    for extension in VIDEO_LOADER_EXTENSIONS {
        Av1Backend
            .probe(&request(extension))
            .unwrap_or_else(|reason| panic!("the loader claims `{extension}`: {reason}"));
    }

    // The exclusions are asserted too, or the list could quietly regrow. GIF is
    // the importer's example -- author GIF is transcoded before runtime -- and
    // AVI stands for the other formats the list used to claim.
    for extension in ["gif", "avi"] {
        assert!(
            Av1Backend.probe(&request(extension)).is_err(),
            "no backend demuxes `{extension}`, so the loader must not claim it"
        );
        assert!(
            !VIDEO_LOADER_EXTENSIONS.contains(&extension),
            "`{extension}` is back in the loader list"
        );
    }
}

#[test]
fn a_clip_exposes_its_bytes_without_naming_a_backend() {
    // The clip is opened from memory, so the source it publishes must be the
    // bytes themselves rather than a path materialised for a decoder.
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
fn no_surface_over_a_memory_clip_ever_touches_the_filesystem() {
    // The reason the source trait is range-readable rather than path-shaped: a
    // clip in a packed asset archive is a byte range with no path of its own,
    // and the previous backend had to copy that range to a temporary file
    // before it could open anything. Nothing on the runtime path does now, so
    // the property to hold is the absence of a path rather than the sharing of
    // one spooled file.
    let clip = VideoClip::from_bytes(WEBM).expect("load fixture");
    assert!(
        clip.source().path().is_none(),
        "a memory-backed clip has no path and must not acquire one"
    );

    let decoders: Vec<_> = (0..4)
        .map(|_| clip.open_decoder(DecodeThreads::default()).expect("open"))
        .collect();
    assert_eq!(decoders.len(), 4);
    assert!(
        clip.source().path().is_none(),
        "opening decoders must not spool the container"
    );
}

#[test]
fn a_clip_reports_which_backend_decodes_it() {
    // Per device, not per build, so it cannot be inferred from the target and
    // has to be carried with the stream.
    let clip = VideoClip::from_bytes(WEBM).expect("load fixture");
    let (_, selection) = clip
        .open_decoder(DecodeThreads::default())
        .expect("a backend accepts the fixture");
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
    let (_, selection) =
        open_with_audio(&clip, VideoAudioCodec::Opus).expect("the canonical profile is served");
    assert_eq!(selection.chosen, BackendId::Av1Software);
}

/// Outside the canonical profile there is nothing left to fall to, and the
/// refusal has to say what was refused: "no backend accepted it" alone leaves
/// the importer with nothing to tell a person.
#[test]
fn a_clip_with_a_foreign_soundtrack_is_refused_by_name() {
    use crate::decode::registry::{DeclineReason, SelectionError, Unsupported};

    let clip = VideoClip::from_bytes(WEBM).expect("load fixture");
    // The container's own audio is Opus; what the request names is what the
    // backends answer about, and this asks for one no backend can decode.
    let error = open_with_audio(&clip, VideoAudioCodec::Aac)
        .err()
        .expect("nothing in the engine decodes AAC");

    let SelectionError::NoBackend(declined) = error else {
        panic!("expected every backend to decline, got {error}");
    };
    let declined = declined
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
) -> Result<
    (
        Box<dyn crate::decode::VideoDecoder>,
        crate::decode::registry::Selection,
    ),
    crate::decode::registry::SelectionError,
> {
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
            Arc::clone(clip.source()),
            DecodeOptions::default(),
        )
}

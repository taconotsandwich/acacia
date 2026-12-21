//! Video playback for the Acacia engine.
//!
//! Compressed clips are demuxed and decoded on demand. Decoded frames leave
//! the decoder as planar YUV 4:2:0 and are presented through the dynamic image
//! source each `<video>` element owns; decoded PCM is routed to the audio mixer
//! when the `audio` feature is enabled.
//!
//! # Capabilities
//! * **Decoding behind a registry:** backends are probed against the device and
//!   the first that accepts serves the clip, degrading to one that runs
//!   everywhere. Which one was chosen, and why the others declined, is
//!   readable from the stream. The software AV1 decoder is the one that always
//!   ships, and it is what the others degrade to.
//! * **Multiple simultaneous videos** — each `<video>` element owns one dynamic
//!   image source, so each samples its own GPU texture.
//! * **Full transport:** play / pause / stop / **seek** through
//!   [`VideoState`], **loop** and **playback speed** from the element's own
//!   attributes, and time / length / progress / state read back off
//!   [`VideoState`] (feature `ui`).
//! * **Audio + A/V sync** (feature `audio`, default on): a clip's PCM is routed
//!   to the `acacia-audio` mixer and the video frame is locked to the audio
//!   sample clock so sound and video share one transport clock.

// Audio routing serves the playback session rather than any one presenter,
// so it follows the `audio` feature alone.
pub mod artifact;
#[cfg(feature = "audio")]
pub(crate) mod audio_route;
pub mod audio_settings;
#[cfg(feature = "audio")]
pub(crate) mod audio_stream;
#[cfg(any(feature = "authoring", feature = "ui"))]
pub mod authoring;
pub mod clip;
pub mod contract;
pub mod control;
pub mod decode;
pub mod engine;
pub mod error;
pub mod events;
pub mod filesystem;
pub mod format;
pub mod instance;
pub mod plugin;
pub mod presentation;
pub mod session;
pub mod snapshot;
pub mod source;
pub mod stream;
#[cfg(feature = "ui")]
pub mod ui;
pub(crate) mod worker;

#[cfg(any(feature = "authoring", feature = "ui"))]
pub use authoring::{
    VIDEO_AUTHORING_OWNER, VIDEO_AUTHORING_SCHEMA_VERSION, VIDEO_RUNTIME_EXTENSION, video_authoring_fragment,
};
#[cfg(any(test, feature = "counter-benchmarks"))]
#[path = "tests/test_allocation/mod.rs"]
mod test_allocation;

pub use artifact::{
    CANONICAL_VIDEO_ARTIFACT_MAGIC, CANONICAL_VIDEO_ARTIFACT_VERSION, canonical_video_artifact_header,
    encode_canonical_video_artifact, parse_canonical_video_artifact,
};
pub use audio_settings::VideoAudioSettings;
pub use clip::{IMPORTABLE_VIDEO_EXTENSIONS, VIDEO_LOADER_EXTENSIONS, VideoClip, VideoClipLoader, VideoMetadata};
pub use control::VideoSurface;
pub use decode::registry::{
    BackendId, BackendPolicy, BackendRegistry, DeclineReason, Declined, DecodeBackend, DecodeOptions, DecodeRequest,
    Selection, SelectionError, Unsupported, VIDEO_BACKEND_CAPABILITY_IDENTIFIERS_VERSION,
};
pub use decode::{
    AudioTrack, ColorMatrix, ColorPrimaries, ColorRange, CropRect, DecodeInterrupt, Demuxer, DisplayGeometry,
    FrameColor, FramePayload, FrameTimeline, GpuNv12Frame, InterruptFlag, Packet, Placed, PlaneError, Rotation,
    SeekLanding, TransferFunction, VideoAudioMetadata, VideoDecoder, VideoError, VideoFrame, VideoTrack, Yuv420Planes,
    default_registry, install_backends,
};
pub use error::{VideoErrorCategory, VideoPlaybackError, VideoPresentationError};
pub use events::{
    VIDEO_EVENT_CAPACITY, VIDEO_EVENT_DISCRIMINANTS_VERSION, VideoEvent, VideoEventKind, VideoEventQueue,
    flush_video_events, publish_video_event_to_queue, video_event_spec,
};
pub use filesystem::{FilesystemSources, VideoFilesystemSettings};
pub use format::{VideoAudioCodec, VideoCodec, VideoContainer};
pub use instance::{SourceRequest, VideoState, VideoSurfaceId, VideoSurfaceToken};
pub use plugin::VideoPlugin;
pub use presentation::{VideoFit, VideoPresentation};
#[cfg(feature = "audio")]
pub use session::AudioRoute;
pub use session::clock::{ClockSource, ClockStep, Motion, PlaybackClock};
pub use session::{AudioTick, PlaybackSession, PresentedFrame, SessionUpdate, VideoPlaybackState, VideoReadiness};
pub use snapshot::VideoSnapshot;
pub use source::{FileSource, MemorySource, VideoSource};
pub use stream::StreamState;

/// Version accepted before video ABI records are written or interpreted.
pub const VIDEO_MANAGED_ABI_VERSION: u32 = 0;

/// The media contract moves as one version, and this is where that is stated.
///
/// Six surfaces are versioned: the managed ABI structures, the event
/// discriminants, the backend capability identifiers, the canonical
/// transcoded artifact, the importer's transcode profile, and `VideoClip`
/// metadata. Five carry a constant; `VideoClip` metadata carries none because
/// it is read back out of the artifact rather than stored beside it, so the
/// artifact's version is its version. The importer's profile is asserted where
/// it is used, in `acacia-import`, because the crate that produces artifacts
/// depends on this one rather than the other way round.
///
/// The four constants reachable from here are held equal rather than allowed
/// to drift independently. A player reads events, capabilities, and artifacts
/// through one ABI handshake, so four numbers it could compare separately
/// would be four chances to accept three quarters of a contract.
const _: () = {
    assert!(VIDEO_EVENT_DISCRIMINANTS_VERSION == VIDEO_MANAGED_ABI_VERSION);
    assert!(VIDEO_BACKEND_CAPABILITY_IDENTIFIERS_VERSION == VIDEO_MANAGED_ABI_VERSION);
    assert!(CANONICAL_VIDEO_ARTIFACT_VERSION == VIDEO_MANAGED_ABI_VERSION);
};

#[cfg(feature = "ui")]
pub use ui::{VideoUIExtension, video_ui_bind_pump};

#[cfg(all(
    test,
    feature = "ui",
    feature = "audio",
    any(
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"),
        all(target_os = "windows", target_arch = "x86_64")
    )
))]
#[path = "tests/packed_lifecycle/mod.rs"]
mod packed_lifecycle;

#[cfg(any(test, feature = "benchmarks"))]
pub mod workloads;

pub mod script;

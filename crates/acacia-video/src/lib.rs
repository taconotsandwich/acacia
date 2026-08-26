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
//!   readable from the stream. FFmpeg is the only backend compiled in today.
//! * **Multiple simultaneous videos** — each `<video>` element owns one dynamic
//!   image source, so each samples its own GPU texture.
//! * **Full transport:** play / pause / stop / **seek** through
//!   [`UiVideoStreams`], **loop** and **playback speed** from the element's own
//!   attributes, and time / length / progress / state read back off
//!   [`VideoState`] (feature `ui`).
//! * **Audio + A/V sync** (feature `audio`, default on): a clip's PCM is routed
//!   to the `acacia-audio` mixer and the video frame is locked to the audio
//!   sample clock so sound and video share one transport clock.

// Audio routing exists to serve the UI presenter: every entry point is
// called from `ui.rs`. Without `ui` there is no presenter to route for,
// so the module would compile dead.
#[cfg(all(feature = "audio", feature = "ui"))]
pub(crate) mod audio_route;
#[cfg(feature = "authoring")]
pub mod authoring;
pub mod clip;
pub mod decode;
pub mod events;
pub mod format;
pub mod instance;
pub mod plugin;
pub mod source;
#[cfg(feature = "ui")]
pub mod stream;
#[cfg(feature = "ui")]
pub mod ui;

#[cfg(feature = "authoring")]
pub use authoring::{
    video_authoring_fragment, VIDEO_AUTHORING_OWNER, VIDEO_AUTHORING_SCHEMA_VERSION,
    VIDEO_RUNTIME_EXTENSION,
};
pub use clip::{
    VideoClip, VideoClipLoader, VideoMetadata, IMPORTABLE_VIDEO_EXTENSIONS, VIDEO_LOADER_EXTENSIONS,
};
pub use decode::registry::{
    BackendId, BackendPolicy, BackendRegistry, DeclineReason, Declined, DecodeBackend,
    DecodeOptions, DecodeRequest, Selection, SelectionError, Unsupported,
};
pub use decode::{
    default_registry, ColorMatrix, ColorRange, DecodeInterrupt, FramePayload, PlaneError,
    VideoAudioMetadata, VideoAudioTrack, VideoDecoder, VideoError, VideoFrame, Yuv420Planes,
};
pub use events::{VideoEvent, VideoEventKind, VideoEventQueue, VIDEO_EVENT_CAPACITY};
pub use format::{VideoAudioCodec, VideoCodec, VideoContainer};
pub use instance::{PlaybackState, VideoPlayback, VideoState, VideoSurfaceId};
pub use plugin::VideoPlugin;
pub use source::{FileSource, MemorySource, VideoSource};

#[cfg(feature = "ui")]
pub use stream::StreamState;

#[cfg(feature = "ui")]
pub use ui::{video_ui_bind_pump, UiVideoStreams, VideoCommand, VideoUiExtension};

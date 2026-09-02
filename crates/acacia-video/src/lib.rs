//! Video playback for the Acacia engine.
//!
//! FFmpeg demuxes and decodes compressed clips on demand. Decoded RGBA frames
//! are presented through keyed `<Video>` UI textures; decoded PCM is routed to
//! the audio mixer when the `audio` feature is enabled.
//!
//! # Capabilities
//! * **One backend:** FFmpeg handles container probing, metadata, video, audio,
//!   scaling, resampling, and seeking for every clip.
//! * **Multiple simultaneous videos** — each `<Video>` element samples its own
//!   GPU texture (the UI image pipeline binds per-node texture keys).
//! * **Full transport:** play / pause / stop / **loop** / **playback speed** /
//!   **seek**, plus time / length / progress / frame / dimension / state
//!   read-back, driven by `<Video>` element attributes (feature `ui`).
//! * **Audio + A/V sync** (feature `audio`, default on): a clip's PCM is routed
//!   to the `acacia-audio` mixer and the video frame is locked to the audio
//!   sample clock so sound and video share one transport clock.

#[cfg(feature = "audio")]
pub(crate) mod audio_route;
#[cfg(feature = "authoring")]
pub mod authoring;
pub mod clip;
pub mod decode;
pub mod events;
pub mod instance;
pub mod plugin;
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
pub use decode::ffmpeg::FfmpegDecoder;
pub use decode::{VideoAudioMetadata, VideoAudioTrack, VideoError, VideoFrame};
pub use events::{VideoEvent, VideoEventKind};
pub use instance::{PlaybackState, SurfaceId, VideoPlayback, VideoState};
pub use plugin::VideoPlugin;

#[cfg(feature = "ui")]
pub use stream::StreamState;

#[cfg(feature = "ui")]
pub use ui::{ui_video_system, video_ui_bind_system, UiVideoStreams};

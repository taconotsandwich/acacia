//! Video playback for the Acacia engine.
//!
//! Decodes video to RGBA frames behind a codec-agnostic [`decode::VideoDecoder`]
//! seam and presents them through a `<Video>` UI element.
//!
//! # Capabilities
//! * **Codecs (pure Rust, no C dependencies, CI-safe everywhere):** animated
//!   **GIF** ([`decode::gif::GifDecoder`]) and **Motion-JPEG in AVI**
//!   ([`decode::avi::AviDecoder`]), the latter with full color and an optional
//!   PCM audio track. The loader content-sniffs the container.
//! * **Multiple simultaneous videos** — each `<Video>` element samples its own
//!   GPU texture (the UI image pipeline binds per-node texture keys).
//! * **Full transport:** play / pause / stop / **loop** / **playback speed** /
//!   **seek**, plus time / length / progress / frame / dimension / state
//!   read-back — driven by `<Video>` element attributes (feature `ui`) or a
//!   `VideoPlayer` ECS component (feature `world`).
//! * **Explicit presentation modes:** the UI `<Video>` element (feature `ui`)
//!   and an in-world [`components::VideoPlayer`] component (feature `world`)
//!   share one codec/clip/transport path. World players present via
//!   [`components::VideoRenderMode`] as material override or API-only texture.
//! * **Audio + A/V sync** (feature `audio`, default on): a clip's PCM is routed
//!   to the `acacia-audio` mixer and the video frame is locked to the audio
//!   sample clock so it can never drift ([`av_sync`]). Shared by both surfaces.
//!
//! * **Compressed containers** (feature `codec-ffmpeg`, off by default): **AV1**
//!   and **H.264** video plus **Opus**/**AAC** audio in **WebM**/**MP4**,
//!   demuxed and decoded through the `ffmpeg-next` binding to FFmpeg's C
//!   libraries and fed into the same [`decode::VideoDecoder`] seam. Off by
//!   default so a plain build links no FFmpeg.
//!
//! # Remaining work
//! * Whole clips are decoded up front; a streaming/threaded decoder would plug
//!   into the same [`decode::VideoDecoder`] seam for very large videos.
//! * VP9 (its Rust bindings need `nasm`) and platform hardware decoders (which
//!   need their target-OS SDKs) would extend the same seam.

#[cfg(feature = "audio")]
pub(crate) mod audio_route;
pub mod av_sync;
pub mod baked;
pub mod clip;
#[cfg(feature = "world")]
pub mod components;
pub mod decode;
pub mod events;
pub mod instance;
#[cfg(feature = "world")]
pub mod node_descriptors;
pub mod plugin;
#[cfg(any(feature = "world", feature = "ui"))]
pub mod stream;
#[cfg(feature = "ui")]
pub mod ui;
#[cfg(feature = "world")]
pub mod world;

pub use av_sync::{decide, target_index, SyncAction};
pub use baked::{parse_baked, write_baked, BAKED_MAGIC, BAKED_VIDEO_V1};
pub use clip::{VideoClip, VideoClipLoader, VideoSource};
pub use decode::{frame_index_at, VideoAudioTrack, VideoCodec, VideoDecoder, VideoFrame};
pub use events::{VideoEvent, VideoEventKind};
pub use instance::{PlaybackState, SurfaceId, VideoPlayback, VideoState};
pub use plugin::VideoPlugin;

#[cfg(any(feature = "world", feature = "ui"))]
pub use stream::StreamState;

#[cfg(feature = "ui")]
pub use ui::{ui_video_system, video_ui_bind_system, UiVideoStreams};

#[cfg(feature = "world")]
pub use components::{VideoPlayer, VideoRenderMode};
#[cfg(feature = "world")]
pub use node_descriptors::register_video_descriptors;
#[cfg(feature = "world")]
pub use world::{video_world_system, WorldVideoStreams, WorldVideoTextures};

#[cfg(feature = "codec-ffmpeg")]
pub use decode::ffmpeg::FfmpegDecoder;

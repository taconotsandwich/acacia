//! Video playback presented by mounted UI elements.
//!
//! The UI extension owns attachment and presentation; PlaybackSession owns
//! transport, decoding and audio. Game code controls the same sessions through
//! VideoState, without a second command queue in the UI.

use crate::instance::{VideoState, VideoSurfaceId};
use acacia_ui_mount::{UIExtensionFrame, UIMountedExtension};

mod bind;
mod markup;
mod presentation;
mod resolve;
mod scratch;
mod session_lifecycle;
mod update;

pub use bind::video_ui_bind_pump;
pub(crate) use markup::AuthoredSurface;
pub(crate) use scratch::VideoUIScratch;

pub struct VideoUIExtension;

impl UIMountedExtension for VideoUIExtension {
    fn key(&self) -> &'static str {
        crate::authoring::VIDEO_RUNTIME_EXTENSION
    }
    fn elements(&self) -> &'static [&'static str] {
        &["video"]
    }
    fn values(&self) -> &'static [&'static str] {
        crate::authoring::VIDEO_ATTRIBUTES
    }
    fn update(&self, frame: &mut UIExtensionFrame<'_>) {
        update::update(frame);
    }
}

#[cfg(feature = "audio")]
type OptionalAudioState<'a> = Option<&'a acacia_audio::engine::AudioState>;
#[cfg(not(feature = "audio"))]
type OptionalAudioState<'a> = ();

#[cfg(test)]
#[path = "tests/ui/mod.rs"]
mod tests;

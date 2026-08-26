//! UI integration for the `<video>` element.
//!
//! Video is an engine package: a document that writes `<video>` records that it
//! needs `acacia-video.ui`, and a runtime that has the plugin registers
//! [`VideoUiExtension`] under that key. acacia-ui then hands this package the
//! elements it owns -- as handles, once, at mount -- and runs it once a frame.
//! There is no DOM scan here, no node index used as an identity, and no CSS
//! written back: what a `<video>` presents is a dynamic image source this
//! package attaches to it and feeds frames to.
//!
//! Two pieces do that:
//!
//! * [`VideoUiExtension`] (LateUpdate, through acacia-ui's extension driver)
//!   keeps a [`crate::VideoPlayback`] per element in sync with its attributes
//!   (`src`, `loop`, `autoplay`, `playback-speed`), applies queued transport
//!   commands, and advances the playback clock.
//! * [`video_ui_bind_pump`] (a paint frame pump, run from the UI's GPU upload)
//!   submits each changed decoded frame to the element's dynamic image source.

use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime};

use crate::clip::VideoClip;
use crate::decode::VideoFrame;
use crate::instance::{SurfaceId, VideoState};
use crate::stream::StreamState;
use acacia_app::Time;
use acacia_core::AssetId;
use acacia_ecs::Resource;
use acacia_loader::{AssetError, AssetServer, Handle, HandleState};
use acacia_ui::{UiExtensionElement, UiExtensionFrame, UiMountedExtension};
use uuid::Uuid;

pub use bind::video_ui_bind_pump;
pub use transport::VideoCommand;

mod bind;
mod transport;
mod update;

/// The element tag this package owns.
const VIDEO_ELEMENTS: &[&str] = &["video"];

#[derive(Clone, Debug, PartialEq, Eq)]
struct SourceFingerprint {
    len: u64,
    modified: Option<SystemTime>,
}

#[derive(Clone, Debug)]
struct FailedSource {
    src: String,
    fingerprint: Option<SourceFingerprint>,
    attempts: u8,
    retry_at: Instant,
}

impl FailedSource {
    fn capture(src: &str, attempts: u8) -> Self {
        let multiplier = 1u32 << u32::from(attempts.min(5));
        Self {
            src: src.to_string(),
            fingerprint: source_fingerprint(src),
            attempts,
            retry_at: Instant::now() + Duration::from_millis(250).saturating_mul(multiplier),
        }
    }

    fn is_same_source(&self, src: &str) -> bool {
        self.src == src && self.fingerprint == source_fingerprint(src)
    }
}

/// Per-element FFmpeg workers, polled in `LateUpdate` and uploaded in
/// `PreRender` without blocking either phase on decode work.
#[derive(Default)]
pub struct UiVideoStreams {
    map: HashMap<SurfaceId, StreamState>,
    failures: HashMap<SurfaceId, FailedSource>,
    /// Transport requests waiting for the next update, in the order they were
    /// made.
    commands: Vec<(SurfaceId, VideoCommand)>,
    /// The mixer voice each element's audio plays on. Allocated on demand and
    /// released with the element, so two videos never share a voice.
    voices: HashMap<SurfaceId, u32>,
    next_voice: u32,
}

impl Resource for UiVideoStreams {}

impl UiVideoStreams {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    pub fn current_for(&self, id: SurfaceId) -> Option<&VideoFrame> {
        self.map.get(&id).and_then(|s| s.current())
    }

    fn current_with_revision(&self, id: SurfaceId) -> Option<(&VideoFrame, u64)> {
        let stream = self.map.get(&id)?;
        Some((stream.current()?, stream.revision()))
    }

    /// The mixer voice this element plays its audio on.
    fn voice_for(&mut self, id: SurfaceId) -> u32 {
        if let Some(&voice) = self.voices.get(&id) {
            return voice;
        }
        loop {
            self.next_voice = if self.next_voice >= 0x7fff_ffff {
                1
            } else {
                self.next_voice + 1
            };
            let voice = 0x8000_0000 | self.next_voice;
            if !self.voices.values().any(|existing| *existing == voice) {
                self.voices.insert(id, voice);
                return voice;
            }
        }
    }

    /// Drop everything this element held: its worker, its failure backoff, its
    /// queued commands and its voice.
    fn forget(&mut self, id: SurfaceId) {
        self.map.remove(&id);
        self.failures.remove(&id);
        self.voices.remove(&id);
        self.commands.retain(|(queued, _)| *queued != id);
    }
}

fn source_fingerprint(src: &str) -> Option<SourceFingerprint> {
    let metadata = std::fs::metadata(src).ok()?;
    Some(SourceFingerprint {
        len: metadata.len(),
        modified: metadata.modified().ok(),
    })
}

/// Resolve a catalog key first, with direct filesystem paths reserved for
/// external/development sources that are not present in the catalog.
fn load_clip(server: &AssetServer, src: &str) -> Result<(Handle<VideoClip>, bool), String> {
    match server.load_key::<VideoClip>(src) {
        Ok(handle) => {
            let handle = if matches!(handle.state(), HandleState::Failed | HandleState::Missing) {
                server.retry::<VideoClip>(handle.id())
            } else {
                handle
            };
            return Ok((handle, false));
        }
        Err(AssetError::NotFound(_)) => {}
        Err(error) => return Err(format!("load video asset '{src}': {error}")),
    }

    let bytes = std::fs::read(src).map_err(|e| format!("read '{src}': {e}"))?;
    let namespace = Uuid::new_v5(&Uuid::NAMESPACE_URL, b"acacia://runtime/video");
    let id = AssetId::from_uuid(Uuid::new_v5(&namespace, &bytes));
    let handle = server.load_from_bytes::<VideoClip>(id, &bytes);
    if handle.state() == HandleState::Failed {
        let detail = handle
            .error()
            .map(|error| error.to_string())
            .unwrap_or_else(|| "unknown loader error".to_string());
        drop(handle);
        server.release(id);
        return Err(format!("decode '{src}' failed: {detail}"));
    }
    Ok((handle, true))
}

#[cfg(feature = "audio")]
type OptionalAudioState<'a> = Option<&'a acacia_audio::AudioState>;
#[cfg(not(feature = "audio"))]
type OptionalAudioState<'a> = ();

// Without `audio` the state handle is a unit placeholder that keeps one call
// shape across both builds, so the parameter goes unread there.
#[cfg_attr(not(feature = "audio"), allow(unused_variables))]
fn remove_playback(
    state: &mut VideoState,
    id: SurfaceId,
    server: &AssetServer,
    audio_state: OptionalAudioState<'_>,
) {
    let Some(playback) = state.playbacks.remove(&id) else {
        return;
    };
    #[cfg(feature = "audio")]
    let playback = {
        let mut playback = playback;
        crate::audio_route::stop_audio(&mut playback, audio_state);
        playback
    };
    let asset_id = playback.clip.id();
    let release_transient = playback.transient_asset
        && !state
            .playbacks
            .values()
            .any(|other| other.transient_asset && other.clip.id() == asset_id);
    drop(playback);
    if release_transient {
        server.release(asset_id);
    }
}

/// What this package does with the `<video>` elements it owns.
pub struct VideoUiExtension;

impl UiMountedExtension for VideoUiExtension {
    fn key(&self) -> &'static str {
        crate::authoring::VIDEO_RUNTIME_EXTENSION
    }

    fn elements(&self) -> &'static [&'static str] {
        VIDEO_ELEMENTS
    }

    fn values(&self) -> &'static [&'static str] {
        crate::authoring::VIDEO_ATTRIBUTES
    }

    fn update(&self, frame: &mut UiExtensionFrame<'_>) {
        update::advance_elements(frame);
    }

    /// The element is gone: its playback, its worker and its audio voice go
    /// with it. Its dynamic image source is retired by acacia-ui, which is the
    /// half that knows the element stopped existing.
    fn on_unmount(&self, frame: &mut UiExtensionFrame<'_>, element: UiExtensionElement) {
        let id: SurfaceId = (element.canvas, element.node);
        let Some(mut state) = frame.world.remove_resource::<VideoState>() else {
            return;
        };
        let Some(mut streams) = frame.world.remove_resource::<UiVideoStreams>() else {
            frame.world.insert_resource(state);
            return;
        };
        {
            let server = frame.world.get_resource::<AssetServer>();
            #[cfg(feature = "audio")]
            let audio = frame.world.get_resource::<acacia_audio::AudioState>();
            #[cfg(feature = "audio")]
            let audio_state = audio.as_deref();
            #[cfg(not(feature = "audio"))]
            let audio_state = ();
            if let Some(server) = server.as_deref() {
                remove_playback(&mut state, id, server, audio_state);
            } else {
                state.playbacks.remove(&id);
            }
            streams.forget(id);
        }
        frame.world.insert_resource(streams);
        frame.world.insert_resource(state);
    }
}

/// The frame time an update advances playback by.
fn delta_seconds(frame: &UiExtensionFrame<'_>) -> f64 {
    frame
        .world
        .get_resource::<Time>()
        .map_or(0.0, |time| f64::from(time.delta_secs()))
}

//! Transport requests for a mounted `<video>` element.
//!
//! Playback used to be driven by writing `data-playing` / `data-seek` onto the
//! node and read back by parsing `data-position` / `data-duration` / `data-state`
//! off it. That made the DOM a command bus: strings parsed every frame, one-shot
//! values that had to be cleared after being read, and status the cascade could
//! overwrite. A caller now names the element and says what it wants, and reads
//! the answer off [`crate::VideoState`], which is where playback actually lives.

use super::UiVideoStreams;
use crate::instance::{PlaybackState, SurfaceId, VideoPlayback};

/// What a caller asked one `<video>` element to do.
///
/// Requests queue in the order they are made and are applied by the next
/// update, so two requests in one frame resolve the way they were issued
/// rather than the way the DOM happened to be read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VideoCommand {
    /// Play from the current position. A clip that already ran to its end
    /// starts again from the beginning.
    Play,
    /// Hold the current position.
    Pause,
    /// Stop and rewind to the beginning.
    Stop,
    /// Move to this position, in seconds, clamped to the clip.
    Seek(f64),
}

impl UiVideoStreams {
    /// Queue `command` for `id`.
    pub fn command(&mut self, id: SurfaceId, command: VideoCommand) {
        self.commands.push((id, command));
    }

    /// Play `id` from where it stands.
    pub fn play(&mut self, id: SurfaceId) {
        self.command(id, VideoCommand::Play);
    }

    /// Hold `id` where it stands.
    pub fn pause(&mut self, id: SurfaceId) {
        self.command(id, VideoCommand::Pause);
    }

    /// Stop `id` and rewind it.
    pub fn stop(&mut self, id: SurfaceId) {
        self.command(id, VideoCommand::Stop);
    }

    /// Move `id` to `seconds`.
    pub fn seek(&mut self, id: SurfaceId, seconds: f64) {
        self.command(id, VideoCommand::Seek(seconds));
    }

    /// The requests `id` is still waiting on, in the order they were made.
    pub fn queued(&self, id: SurfaceId) -> impl Iterator<Item = VideoCommand> + '_ {
        self.commands
            .iter()
            .filter(move |(queued, _)| *queued == id)
            .map(|(_, command)| *command)
    }

    /// Move everything queued for `id` into `out`, in order.
    pub(super) fn take_commands(&mut self, id: SurfaceId, out: &mut Vec<VideoCommand>) {
        out.clear();
        if self.commands.is_empty() {
            return;
        }
        self.commands.retain(|(queued, command)| {
            if *queued == id {
                out.push(*command);
                false
            } else {
                true
            }
        });
    }
}

/// Apply the part of a request that does not need the decoded clip, reporting
/// the position a [`VideoCommand::Seek`] asked for.
///
/// A seek is held back because clamping it needs the clip's duration, which is
/// not known until the handle has loaded. The last one wins: two seeks in one
/// frame land where the caller last asked, without decoding the position in
/// between.
pub(super) fn apply_commands(pb: &mut VideoPlayback, commands: &[VideoCommand]) -> Option<f64> {
    let mut seek = None;
    for command in commands {
        match command {
            VideoCommand::Play => pb.state = PlaybackState::Playing,
            VideoCommand::Pause => {
                if pb.state == PlaybackState::Playing {
                    pb.state = PlaybackState::Paused;
                }
            }
            VideoCommand::Stop => {
                pb.state = PlaybackState::Stopped;
                pb.clock = 0.0;
                pb.audio_loop_index = 0;
                pb.started_emitted = false;
                seek = Some(0.0);
            }
            VideoCommand::Seek(seconds) => {
                if seconds.is_finite() {
                    seek = Some(*seconds);
                }
            }
        }
    }
    seek
}

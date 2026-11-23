//! Music scheduling on a segment's own timeline. All of it runs on the game
//! thread inside `AudioEvents::update`, so the renderer sees only the commands
//! it causes.

mod boundary;
mod cursor;
mod instrument;
mod jump;
mod playhead;
mod switch;
mod trigger;

use super::{EventInstance, EventState};
use acacia_audio_mixer::event::AudioEventId;

pub(super) use boundary::{local_boundary, music_boundary};
pub(super) use cursor::{HeldSegment, PlaylistRun};
pub(super) use jump::{EventJump, MusicEntry, entry_seconds, stop_event_voices_at};
pub use trigger::TriggerStatus;

/// What an event's music scheduling keeps between ticks.
#[derive(Default)]
pub(super) struct MusicState {
    /// A destination took over. The event's voices only finish their tail and
    /// its controls and state pass through to the child.
    pub shell: bool,
    /// Started under a source that has not handed over yet. It may play its
    /// scheduled start but does not begin a transition of its own.
    pub held: bool,
    /// A destination whose request was replaced, for the next tick to stop.
    pub superseded: Option<AudioEventId>,
    /// Where a playlist is, from its first tick.
    pub playlist: Option<PlaylistRun>,
    /// Where a music switch is.
    pub switch: switch::SwitchRun,
    /// What the triggers posted on this event have done.
    pub triggers: trigger::TriggerState,
}

/// Whether a playlist or music switch whose segment just ended goes on. A stop or
/// an error ends it with what is sounding, and a held segment is for its next tick
/// to settle.
pub(super) fn playlist_continues(instance: &EventInstance) -> bool {
    switch::moves_on(instance)
        || instance.music.playlist.as_ref().is_some_and(|run| {
            run.held.is_some()
                || (instance.state != EventState::Stopping
                    && instance.error.is_none()
                    && !run.exhausted())
        })
}

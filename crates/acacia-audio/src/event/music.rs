//! Music scheduling on a segment's own timeline. All of it runs on the game
//! thread inside `AudioEvents::update`, so the renderer sees only the commands
//! it causes.

mod boundary;
mod jump;
mod playhead;

use super::AudioEventId;

pub(super) use boundary::local_boundary;
pub(super) use jump::EventJump;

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
}

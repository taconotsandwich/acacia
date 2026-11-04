//! Music scheduling on a segment's own timeline. All of it runs on the game
//! thread inside `AudioEvents::update`, so the renderer sees only the commands
//! it causes.

mod boundary;
mod playhead;

pub(super) use boundary::local_boundary;

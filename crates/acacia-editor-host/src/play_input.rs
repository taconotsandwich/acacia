//! What the editor reads for Play each frame.
//!
//! The play child renders offscreen and opens no devices of its own, so the
//! editor reads the devices a package names, such as the machine's gamepads,
//! and forwards what they do.

use acacia_editor::session::EditorSession;

/// A device the editor reads for Play each frame.
pub trait PlayInputPump {
    /// Read what the device did since the last call and forward it while
    /// Play runs. What it did outside Play is dropped, never held for later.
    fn forward(&mut self, session: &mut EditorSession);
}

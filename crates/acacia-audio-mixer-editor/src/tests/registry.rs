//! The editor registry the tests' linked editor reads: the session editor's
//! registrations and this crate's. It lives under `tests/` so the mutation
//! gate, which leaves those files out, never mutates it.

pub(crate) fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|registry| {
        acacia_audio_session_editor::register(registry);
        crate::register(registry);
    });
}

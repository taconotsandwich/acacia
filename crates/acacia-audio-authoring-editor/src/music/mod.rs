//! Interactive music.

mod fields;
mod marker_strip;
mod matrix;
mod playlist;
mod segment;
mod stinger;
mod timeline;
mod timeline_rows;
mod transition_rows;
mod transitions;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    matrix::register_audio_panel(registry);
    playlist::register_audio_panel(registry);
    segment::register_audio_panel(registry);
    stinger::register_audio_panel(registry);
    stinger::register_document_check(registry);
    timeline::register_audio_panel(registry);
    transitions::register_audio_panel(registry);
}

#[cfg(test)]
#[path = "../tests/music.rs"]
mod tests;

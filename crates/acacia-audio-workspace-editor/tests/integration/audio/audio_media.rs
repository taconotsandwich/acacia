//! Clip audition, input, MIDI and recording in the running editor.

use acacia_ui_api::UiBindingId;
use acacia_ui_mount::presentation_binding;

use crate::audio_documents::Documents;
use crate::*;

#[path = "audio_media/audition.rs"]
mod audition;
#[path = "audio_media/input.rs"]
mod input;
#[path = "audio_media/midi.rs"]
mod midi;
#[path = "audio_media/recording.rs"]
mod recording;

/// The text bound to `name` in whichever window has it.
fn bound(editor: &Documents, name: &str) -> String {
    let id = UiBindingId::from_name(name);
    editor
        .app
        .world
        .resource::<UIDocumentStore>()
        .iter()
        .find_map(|(_, document)| match presentation_binding(document, id) {
            Ok(Some(value)) => value.as_text().map(str::to_owned),
            _ => None,
        })
        .unwrap_or_default()
}

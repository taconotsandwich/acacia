//! Event instrument authoring in the running editor.

use crate::audio_documents::{AUDIO_WINDOW, Documents, EVENT_PATH};
use crate::{managed_session_turn, pointer_frame, run_until_idle};
use acacia_ui::UiDocumentStore;

#[path = "audio_event/blend.rs"]
mod blend;
#[path = "audio_event/instrument.rs"]
mod instrument;
#[path = "audio_event/played_layers.rs"]
mod played_layers;
#[path = "audio_event/played_programmer.rs"]
mod played_programmer;
#[path = "audio_event/played_sequence.rs"]
mod played_sequence;
#[path = "audio_event/played_switch.rs"]
mod played_switch;
#[path = "audio_event/played_virtual.rs"]
mod played_virtual;
#[path = "audio_event/sequence.rs"]
mod sequence;
#[path = "audio_event/stage.rs"]
pub(super) mod stage;
#[path = "audio_event/switch.rs"]
mod switch;
#[path = "audio_event/variants.rs"]
mod variants;
#[path = "audio_event/virtualization.rs"]
mod virtualization;

const STATUS: &str = "audio-doc-status";
const DIAGNOSTICS: &str = "audio-doc-diagnostics";
const SAVE: &str = "audio-doc-save";
const UNDO: &str = "audio-doc-undo";
const NEXT_PANEL: &str = "audio-doc-next-panel";

/// The package's window with the footstep event open on the panel of `landmark`.
fn open_event(landmark: &str) -> Documents {
    let mut editor = Documents::package_window(AUDIO_WINDOW, |_| {});
    editor.open_asset(EVENT_PATH);
    editor.open_panel(landmark);
    editor
}

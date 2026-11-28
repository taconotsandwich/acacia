//! Mixer, effect, snapshot and state group authoring in the running editor.

#[path = "audio_mixer/bus_bindings.rs"]
mod bus_bindings;
#[path = "audio_mixer/concurrency.rs"]
mod concurrency;
#[path = "audio_mixer/console.rs"]
mod console;
#[path = "audio_mixer/hdr.rs"]
mod hdr;
#[path = "audio_mixer/output.rs"]
mod output;
#[path = "audio_mixer/played_bus.rs"]
mod played_bus;
#[path = "audio_mixer/played_concurrency.rs"]
mod played_concurrency;
#[path = "audio_mixer/played_state.rs"]
mod played_state;
#[path = "audio_mixer/rack.rs"]
mod rack;
#[path = "audio_mixer/routing.rs"]
mod routing;
#[path = "audio_mixer/snapshot.rs"]
mod snapshot;
#[path = "audio_mixer/state_group.rs"]
mod state_group;

use acacia_ui_mount::UiDocumentStore;

use crate::audio_documents::Documents;
use crate::{pointer_frame, run_until_idle};

const MIXER_WINDOW: &str = "acacia-audio.mixer";
const MIXER_PATH: &str = "settings/project/audio_mixer.acaciadata";
const DIAGNOSTICS: &str = "audio-doc-diagnostics";
const UNDO: &str = "audio-doc-undo";
const REDO: &str = "audio-doc-redo";

/// The mixer window on the project's mixer settings, showing its first panel.
fn mixer_editor() -> Documents {
    let mut editor = Documents::package_window(MIXER_WINDOW, |_| {});
    editor.settle("the mixer presents its buses", |editor| {
        editor.shown("mixer-buses").contains("Music")
    });
    editor
}

/// Press `id` at `fraction` of its width and let go.
pub(super) fn drag(editor: &mut Documents, id: &str, fraction: f32) {
    editor.settle(&format!("{id} is shown"), |editor| {
        editor.canvas(id).is_some()
    });
    let canvas = editor.canvas(id).unwrap();
    let at = {
        let store = editor.app.world.resource::<UiDocumentStore>();
        let document = store.get(canvas).unwrap();
        let element = document.element_handle(id).unwrap();
        let rect = acacia_ui_mount::presentation_element_rect(&editor.app.world, document, element)
            .unwrap();
        [
            rect.x + rect.width.get() * fraction,
            rect.y + rect.height.get() / 2.0,
        ]
    };
    pointer_frame(&mut editor.app, at, true);
    pointer_frame(&mut editor.app, at, false);
    run_until_idle(&mut editor.app);
}

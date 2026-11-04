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
#[path = "audio_mixer/rack.rs"]
mod rack;
#[path = "audio_mixer/routing.rs"]
mod routing;
#[path = "audio_mixer/snapshot.rs"]
mod snapshot;
#[path = "audio_mixer/state_group.rs"]
mod state_group;

use acacia_ui::UiDocumentStore;

use crate::audio_documents::Documents;
use crate::{pointer_frame, run_until_idle, type_field};

const MIXER_WINDOW: &str = "acacia-audio.mixer";
const MIXER_PATH: &str = "settings/project/audio_mixer.acaciadata";
const DIAGNOSTICS: &str = "audio-doc-diagnostics";
const NEXT_PANEL: &str = "audio-doc-next-panel";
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

fn canvas(editor: &Documents, id: &str) -> Option<acacia_core::Entity> {
    editor
        .app
        .world
        .resource::<UiDocumentStore>()
        .iter()
        .find(|(_, document)| document.element_handle(id).is_some())
        .map(|(canvas, _)| *canvas)
}

fn disk(editor: &Documents, path: &str) -> String {
    std::fs::read_to_string(editor.project.path().join(path)).unwrap_or_default()
}

/// Move through the window's panels until the one holding `landmark` shows.
fn show_panel(editor: &mut Documents, landmark: &str) {
    for _ in 0..16 {
        if canvas(editor, landmark).is_some() {
            return;
        }
        click(editor, NEXT_PANEL);
        let start = std::time::Instant::now();
        editor.settle(&format!("the next panel after {landmark}"), |editor| {
            canvas(editor, landmark).is_some()
                || start.elapsed() > std::time::Duration::from_secs(2)
        });
    }
    panic!("no panel holds {landmark}");
}

fn type_into(editor: &mut Documents, id: &str, value: &str) {
    editor.settle(&format!("{id} is shown"), |editor| {
        canvas(editor, id).is_some()
    });
    let canvas = canvas(editor, id).unwrap();
    let source = {
        let store = editor.app.world.resource::<UiDocumentStore>();
        let document = store.get(canvas).unwrap();
        let element = document.element_handle(id).unwrap();
        acacia_ui::UiActionSource::new(document, document.resolve(element).unwrap())
    };
    type_field(&mut editor.app, canvas, &source, value);
}

fn click(editor: &mut Documents, id: &str) {
    editor.settle(&format!("{id} is shown"), |editor| {
        canvas(editor, id).is_some()
    });
    let canvas = canvas(editor, id).unwrap();
    let center = {
        let store = editor.app.world.resource::<UiDocumentStore>();
        let document = store.get(canvas).unwrap();
        let element = document.element_handle(id).unwrap();
        let rect =
            acacia_ui::presentation_element_rect(&editor.app.world, document, element).unwrap();
        assert!(
            rect.width.get() > 0.0 && rect.height.get() > 0.0,
            "{id} has no size to click"
        );
        let center = [
            rect.x + rect.width.get() / 2.0,
            rect.y + rect.height.get() / 2.0,
        ];
        let hit = acacia_ui::presentation_hit_test(&editor.app.world, document, center);
        let hit = hit.element.get();
        assert_eq!(
            hit,
            Some(element),
            "{id} at {center:?} is not what a click there reaches"
        );
        center
    };
    pointer_frame(&mut editor.app, center, true);
    pointer_frame(&mut editor.app, center, false);
    run_until_idle(&mut editor.app);
}

/// Press `id` at `fraction` of its width and let go.
fn drag(editor: &mut Documents, id: &str, fraction: f32) {
    editor.settle(&format!("{id} is shown"), |editor| {
        canvas(editor, id).is_some()
    });
    let canvas = canvas(editor, id).unwrap();
    let at = {
        let store = editor.app.world.resource::<UiDocumentStore>();
        let document = store.get(canvas).unwrap();
        let element = document.element_handle(id).unwrap();
        let rect =
            acacia_ui::presentation_element_rect(&editor.app.world, document, element).unwrap();
        [
            rect.x + rect.width.get() * fraction,
            rect.y + rect.height.get() / 2.0,
        ]
    };
    pointer_frame(&mut editor.app, at, true);
    pointer_frame(&mut editor.app, at, false);
    run_until_idle(&mut editor.app);
}

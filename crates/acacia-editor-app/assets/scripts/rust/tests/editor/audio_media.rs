//! Clip audition, input, MIDI and recording in the running editor.

use acacia_ui::{UiBindingValue, presentation_binding};
use acacia_ui_api::{UiBindingId, UiScrollAlignment};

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

fn canvas(editor: &Documents, id: &str) -> Option<acacia_core::Entity> {
    editor
        .app
        .world
        .resource::<UiDocumentStore>()
        .iter()
        .find(|(_, document)| document.element_handle(id).is_some())
        .map(|(canvas, _)| *canvas)
}

fn settle_shown(editor: &mut Documents, id: &str) -> acacia_core::Entity {
    editor.settle(&format!("{id} is shown"), |editor| {
        canvas(editor, id).is_some()
    });
    canvas(editor, id).unwrap()
}

/// Bring the button `id` into view, clear of the scrollbars along the edges of
/// the page it is on, and press it with the pointer.
fn click(editor: &mut Documents, id: &str) {
    let canvas = settle_shown(editor, id);
    {
        let store = editor.app.world.resource_mut::<UiDocumentStore>();
        let document = store.get_mut(canvas).unwrap();
        let element = document.element_handle(id).unwrap();
        acacia_ui::try_presentation_scroll_into_view(
            document,
            None,
            canvas,
            element,
            UiScrollAlignment::Center,
            UiScrollAlignment::Nearest,
        )
        .unwrap();
    }
    run_until_idle(&mut editor.app);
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
        [
            rect.x + rect.width.get() / 2.0,
            rect.y + rect.height.get() / 2.0,
        ]
    };
    pointer_frame(&mut editor.app, center, true);
    pointer_frame(&mut editor.app, center, false);
    run_until_idle(&mut editor.app);
}

/// Type `value` into the field `id`, and leave it.
fn type_into(editor: &mut Documents, id: &str, value: &str) {
    let canvas = settle_shown(editor, id);
    let source = {
        let store = editor.app.world.resource::<UiDocumentStore>();
        let document = store.get(canvas).unwrap();
        let element = document.element_handle(id).unwrap();
        acacia_ui::UiActionSource::new(document, document.resolve(element).unwrap())
    };
    type_field(&mut editor.app, canvas, &source, value);
}

/// The text bound to `name` in whichever window has it.
fn bound(editor: &Documents, name: &str) -> String {
    let id = UiBindingId::from_name(name);
    editor
        .app
        .world
        .resource::<UiDocumentStore>()
        .iter()
        .find_map(|(_, document)| match presentation_binding(document, id) {
            Ok(Some(UiBindingValue::Text(text))) => Some(text.to_string()),
            _ => None,
        })
        .unwrap_or_default()
}

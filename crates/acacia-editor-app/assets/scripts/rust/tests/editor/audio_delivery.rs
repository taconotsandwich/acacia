//! Bank, conversion, localization, dialogue and output settings authoring in the running editor.

use crate::audio_documents::Documents;
use crate::*;

#[path = "audio_delivery/banks.rs"]
mod banks;

fn canvas(editor: &Documents, id: &str) -> Option<acacia_core::Entity> {
    editor
        .app
        .world
        .resource::<UiDocumentStore>()
        .iter()
        .find(|(_, document)| document.element_handle(id).is_some())
        .map(|(canvas, _)| *canvas)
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
        [
            rect.x + rect.width.get() / 2.0,
            rect.y + rect.height.get() / 2.0,
        ]
    };
    pointer_frame(&mut editor.app, center, true);
    pointer_frame(&mut editor.app, center, false);
    run_until_idle(&mut editor.app);
}

/// The id the project gave the asset imported from `path`.
fn asset_id(editor: &Documents, path: &'static str) -> String {
    editor
        .thread
        .handle()
        .with_services(move |services| {
            services
                .session()
                .borrow()
                .snapshot()
                .assets
                .iter()
                .find(|asset| asset.path == path)
                .map(|asset| asset.id.clone())
        })
        .unwrap()
        .unwrap_or_else(|| panic!("no asset at {path}"))
}

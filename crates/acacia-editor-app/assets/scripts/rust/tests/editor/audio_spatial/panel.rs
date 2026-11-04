//! A package window in the running editor, driven through its elements.

use crate::audio_documents::Documents;

use super::*;

pub(super) const TITLE: &str = "audio-doc-title";
pub(super) const STATUS: &str = "audio-doc-status";
pub(super) const DIAGNOSTICS: &str = "audio-doc-diagnostics";
pub(super) const SAVE: &str = "audio-doc-save";
pub(super) const RELOAD: &str = "audio-doc-reload";
pub(super) const UNDO: &str = "audio-doc-undo";
pub(super) const REDO: &str = "audio-doc-redo";
pub(super) const NEXT_PANEL: &str = "audio-doc-next-panel";
pub(super) const CLOSE: &str = "audio-doc-close";

pub(super) struct Panel {
    pub(super) editor: Documents,
}

impl Panel {
    pub(super) fn stop(self) {
        self.editor.stop();
    }

    /// The window's canvas that shows `id`, once one does.
    fn canvas(&mut self, id: &str) -> acacia_core::Entity {
        let of = |editor: &Documents| {
            let store = editor.app.world.resource::<UiDocumentStore>();
            let canvas = store
                .iter()
                .find(|(_, document)| document.element_handle(id).is_some())
                .map(|(canvas, _)| *canvas);
            canvas
        };
        let what = format!("{id} is shown");
        self.editor.settle(&what, |editor| of(editor).is_some());
        of(&self.editor).unwrap()
    }

    pub(super) fn type_into(&mut self, id: &str, value: &str) {
        let canvas = self.canvas(id);
        let source = {
            let store = self.editor.app.world.resource::<UiDocumentStore>();
            let document = store.get(canvas).unwrap();
            let element = document.element_handle(id).unwrap();
            acacia_ui::UiActionSource::new(document, document.resolve(element).unwrap())
        };
        type_field(&mut self.editor.app, canvas, &source, value);
    }

    pub(super) fn click(&mut self, id: &str) {
        let canvas = self.canvas(id);
        let center = {
            let store = self.editor.app.world.resource::<UiDocumentStore>();
            let document = store.get(canvas).unwrap();
            let element = document.element_handle(id).unwrap();
            let rect =
                acacia_ui::presentation_element_rect(&self.editor.app.world, document, element)
                    .unwrap();
            [
                rect.x + rect.width.get() / 2.0,
                rect.y + rect.height.get() / 2.0,
            ]
        };
        pointer_frame(&mut self.editor.app, center, true);
        pointer_frame(&mut self.editor.app, center, false);
        run_until_idle(&mut self.editor.app);
    }

    pub(super) fn settle_shown(&mut self, id: &str, text: &str) {
        let what = format!("{id} shows {text}");
        self.editor.settle(&what, |editor| editor.shown(id) == text);
    }

    pub(super) fn settle_diagnostic(&mut self, part: &str) {
        let what = format!("a diagnostic names {part}");
        self.editor
            .settle(&what, |editor| editor.shown(DIAGNOSTICS).contains(part));
    }
}

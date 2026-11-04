//! A package window in the running editor, driven through its elements.

use crate::audio_documents::Documents;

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

    pub(super) fn type_into(&mut self, id: &str, value: &str) {
        self.editor.type_into(id, value);
    }

    pub(super) fn click(&mut self, id: &str) {
        self.editor.click(id);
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

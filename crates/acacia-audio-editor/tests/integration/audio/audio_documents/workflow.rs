//! What a person going from window to window does with the documents: bring a
//! window up where another shows, save, and close and open a document again.

use super::*;

/// What the hub shows with no document open.
const HOME: &str = "audio-new-name";

impl Documents {
    /// Show `window` in the leaf that shows `over`, the way choosing its tab does.
    pub(crate) fn show_over(&mut self, over: &str, window: &'static str) {
        show_window_over(&mut self.app, &self.thread, over, window);
    }

    /// Save the open document, which has changes to save.
    pub(crate) fn save(&mut self) {
        self.settle_status("Unsaved changes");
        self.click(SAVE);
        self.settle_status("Saved");
    }

    /// Close the hub's document. The mixer keeps its own document open beside the
    /// hub, so the hub's home says the close landed.
    pub(crate) fn close_hub_document(&mut self) {
        self.click(CLOSE);
        self.settle("the hub closes its document", |editor| editor.has(HOME));
    }

    /// Close the hub's document, open the one at `path` again, and wait for its
    /// source panel to read what the file holds.
    pub(crate) fn reopen(&mut self, path: &str) {
        self.close_hub_document();
        self.open_asset(path);
        self.settle("the hub opens the document", |editor| {
            editor.shown(DOCUMENT_TITLE).starts_with(path)
        });
        self.show_source();
        let saved = self.disk(path);
        self.settle_source(&saved);
    }
}

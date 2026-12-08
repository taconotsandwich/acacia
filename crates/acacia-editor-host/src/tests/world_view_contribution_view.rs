use std::sync::{Arc, Mutex};

use super::*;
use crate::world_view::extensions::WorldViewExtension;

struct RecordingExtension(Arc<Mutex<Vec<Option<String>>>>);

impl WorldViewExtension for RecordingExtension {
    fn set_ui_selection(&mut self, id: Option<String>) {
        self.0.lock().unwrap().push(id);
    }
}

#[test]
fn set_ui_selection_highlight_forwards_selection_to_extensions() {
    crate::initialize_editor_registry();
    let mut view = ContributionView::new(64, 64);
    let recorded = Arc::new(Mutex::new(Vec::new()));
    view.extensions
        .push(Box::new(RecordingExtension(Arc::clone(&recorded))));

    view.set_ui_selection_highlight(Some("elem-1".to_string()));
    view.set_ui_selection_highlight(None);

    assert_eq!(*recorded.lock().unwrap(), vec![Some("elem-1".to_string()), None]);
}

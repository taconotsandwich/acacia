use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;

use crate::MainWindow;

mod create;
mod edit;
mod scrub;

pub(super) fn wire_timeline_actions(window: &MainWindow, host: &Rc<RefCell<EditorHost>>) {
    create::wire_timeline_create_actions(window, host);
    edit::wire_timeline_edit_actions(window, host);
    scrub::wire_timeline_scrub_actions(window, host);
}

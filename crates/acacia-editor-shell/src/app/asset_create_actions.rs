use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;

use crate::MainWindow;

mod core;
mod packages;

pub(super) fn wire_asset_create_actions(window: &MainWindow, host: &Rc<RefCell<EditorHost>>) {
    core::wire_core_asset_create_actions(window, host);
    packages::wire_package_asset_create_actions(window, host);
}

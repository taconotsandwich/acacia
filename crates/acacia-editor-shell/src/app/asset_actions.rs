use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use acacia_editor::host::EditorHost;

use crate::viewport_contract::ViewportRenderer;
use crate::MainWindow;

use super::asset_create_actions::wire_asset_create_actions;

mod browser;
mod edit;
mod world;

pub(super) use world::{asset_drag_id, asset_drag_payload};

pub(super) fn wire_asset_actions(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    project_root: &Rc<PathBuf>,
    renderer: &Rc<RefCell<ViewportRenderer>>,
) {
    browser::wire_asset_browser_actions(window, host, project_root);
    wire_asset_create_actions(window, host);
    edit::wire_asset_edit_actions(window, host, project_root);
    world::wire_asset_world_actions(window, host, renderer);
}

use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor_runtime::RuntimePlayBackend;

use crate::managed_editor::ManagedEditorDeclarations;
use crate::MainWindow;

use super::asset_structure_actions::wire_asset_structure_actions;

mod context;
mod hierarchy;
mod nodes;

pub(super) fn wire_world_actions(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    play_backend: &Rc<RefCell<RuntimePlayBackend>>,
    managed_editor: &Rc<RefCell<ManagedEditorDeclarations>>,
    viewport_frame_requests: &Rc<RefCell<u8>>,
    asset_preview_frame_requests: &Rc<RefCell<u8>>,
) {
    context::wire_world_context_actions(window, host, viewport_frame_requests);
    nodes::wire_world_node_actions(window, host, play_backend, managed_editor);
    hierarchy::wire_world_hierarchy_actions(window, host);
    wire_asset_structure_actions(window, host, asset_preview_frame_requests);
}

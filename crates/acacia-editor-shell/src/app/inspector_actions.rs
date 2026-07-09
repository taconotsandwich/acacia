use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor_runtime::RuntimePlayBackend;

use crate::MainWindow;

use super::inspector_component_actions::wire_component_inspector_actions;
use super::inspector_layer_mask_actions::wire_layer_mask_actions;
use super::inspector_node_asset_actions::wire_node_asset_inspector_actions;
use super::inspector_reference_actions::wire_reference_picker_actions;
#[cfg(feature = "editor-package-acacia-ui")]
use super::inspector_ui_actions::wire_ui_document_inspector_actions;

mod fields;
mod overrides;
mod reparent;
mod view;

pub(super) fn wire_inspector_actions(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    play_backend: &Rc<RefCell<RuntimePlayBackend>>,
    playing: &Rc<RefCell<bool>>,
    asset_preview_frame_requests: &Rc<RefCell<u8>>,
) {
    fields::wire_inspector_field_actions(window, host, play_backend, playing);

    #[cfg(feature = "editor-package-acacia-ui")]
    wire_ui_document_inspector_actions(window, host, asset_preview_frame_requests);
    #[cfg(not(feature = "editor-package-acacia-ui"))]
    let _ = asset_preview_frame_requests;

    wire_node_asset_inspector_actions(window, host);
    wire_layer_mask_actions(window, host, playing);
    view::wire_inspector_view_actions(window, host);
    wire_reference_picker_actions(window, host);
    wire_component_inspector_actions(window, host);
    overrides::wire_instance_override_actions(window, host);
    reparent::wire_inspector_reparent_actions(window, host);
}

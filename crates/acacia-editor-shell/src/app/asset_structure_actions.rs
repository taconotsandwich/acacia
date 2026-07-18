use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use slint::ComponentHandle;

use crate::{EditorBridge, MainWindow};

use super::model_helpers::{id_vec, string_model};
use super::surface_sync::{sync_hierarchies_surfaces, sync_inspector_surfaces};
#[cfg(feature = "editor-package-acacia-ui")]
use super::viewport_preview::is_ui_document_preview_asset;
#[cfg(feature = "editor-package-acacia-ui")]
use super::VIEWPORT_SETTLE_FRAME_REQUESTS;
use super::{request_viewport_frames, VIEWPORT_SINGLE_FRAME_REQUEST};

pub(super) fn wire_asset_structure_actions(
    window: &MainWindow,
    host: &Rc<RefCell<EditorHost>>,
    asset_preview_frame_requests: &Rc<RefCell<u8>>,
) {
    let bridge = window.global::<EditorBridge>();
    let actions = window.global::<crate::EditorActions>();

    actions.on_asset_structure_filter_changed({
        let host = Rc::clone(host);
        let asset_preview_frame_requests = Rc::clone(asset_preview_frame_requests);
        let weak = window.as_weak();
        move |value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            window
                .global::<EditorBridge>()
                .set_asset_structure_filter(value);
            let snapshot = host.borrow().service().snapshot();
            sync_hierarchies_surfaces(&window, &snapshot);
            request_viewport_frames(&asset_preview_frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    });

    actions.on_toggle_asset_structure_expand({
        let host = Rc::clone(host);
        let asset_preview_frame_requests = Rc::clone(asset_preview_frame_requests);
        let weak = window.as_weak();
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            let id = id.to_string();
            let mut collapsed = id_vec(&bridge.get_asset_structure_collapsed());
            if let Some(pos) = collapsed.iter().position(|existing| *existing == id) {
                collapsed.remove(pos);
            } else {
                collapsed.push(id);
            }
            bridge.set_asset_structure_collapsed(string_model(collapsed));
            let snapshot = host.borrow().service().snapshot();
            sync_hierarchies_surfaces(&window, &snapshot);
            request_viewport_frames(&asset_preview_frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    });

    actions.on_select_asset_structure_row({
        let host = Rc::clone(host);
        let asset_preview_frame_requests = Rc::clone(asset_preview_frame_requests);
        let weak = window.as_weak();
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            #[cfg(feature = "editor-package-acacia-ui")]
            let asset = bridge.get_asset_structure_selected_asset_id();
            bridge.set_asset_structure_selected_id(id.clone());
            let snapshot = host.borrow().service().snapshot();
            #[cfg(feature = "editor-package-acacia-ui")]
            if snapshot
                .assets
                .iter()
                .any(|entry| entry.id == asset.as_str() && is_ui_document_preview_asset(entry))
            {
                bridge.set_ui_document_selected_asset_id(asset);
                bridge.set_ui_document_selected_element_id(id);
            }
            sync_hierarchies_surfaces(&window, &snapshot);
            sync_inspector_surfaces(&window, &snapshot);
            request_viewport_frames(&asset_preview_frame_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
        }
    });

    #[cfg(feature = "editor-package-acacia-ui")]
    bridge.on_set_asset_preview_ui_mode({
        let host = Rc::clone(host);
        let asset_preview_frame_requests = Rc::clone(asset_preview_frame_requests);
        let weak = window.as_weak();
        move |mode| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let mode = mode.clamp(0, 3);
            let bridge = window.global::<EditorBridge>();
            bridge.set_asset_preview_ui_mode(mode);
            let snapshot = host.borrow().service().snapshot();
            sync_hierarchies_surfaces(&window, &snapshot);
            request_viewport_frames(
                &asset_preview_frame_requests,
                VIEWPORT_SETTLE_FRAME_REQUESTS,
            );
        }
    });
}

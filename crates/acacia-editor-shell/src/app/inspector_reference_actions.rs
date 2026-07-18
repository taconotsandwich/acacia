use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use slint::{ComponentHandle, SharedString};

use crate::{EditorBridge, MainWindow};

use super::model_helpers::{id_vec, string_model};
use super::surface_sync::sync_inspector_surfaces;

pub(super) fn wire_reference_picker_actions(window: &MainWindow, host: &Rc<RefCell<EditorHost>>) {
    let actions = window.global::<crate::EditorActions>();

    actions.on_reference_picker_opened({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |kind, asset_kind| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            bridge.set_reference_kind(kind);
            bridge.set_reference_asset_kind(asset_kind);
            bridge.set_reference_filter(SharedString::new());
            bridge.set_reference_collapsed_folders(string_model(Vec::new()));
            let snapshot = host.borrow().service().snapshot();
            sync_inspector_surfaces(&window, &snapshot);
        }
    });

    actions.on_reference_filter_changed({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            window.global::<EditorBridge>().set_reference_filter(value);
            let snapshot = host.borrow().service().snapshot();
            sync_inspector_surfaces(&window, &snapshot);
        }
    });

    actions.on_reference_toggle_folder({
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |path| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            let path = path.to_string();
            let mut collapsed = id_vec(&bridge.get_reference_collapsed_folders());
            if let Some(pos) = collapsed.iter().position(|existing| *existing == path) {
                collapsed.remove(pos);
            } else {
                collapsed.push(path);
            }
            bridge.set_reference_collapsed_folders(string_model(collapsed));
            let snapshot = host.borrow().service().snapshot();
            sync_inspector_surfaces(&window, &snapshot);
        }
    });
}

use slint::{ComponentHandle, SharedString};

use crate::InspectorContract;

use super::action_surface::ActionSurface;
use super::model_helpers::{id_vec, string_model};
use super::surface_sync::sync_inspector_surfaces;
use super::ActionContext;

pub(super) fn wire_reference_picker_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let panel = surface.global::<crate::InspectorContract>();

    panel.on_reference_picker_opened({
        let context = context.clone();
        let weak = window.as_weak();
        move |kind, asset_kind| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let panel = window.global::<InspectorContract>();
            panel.set_reference_kind(kind);
            panel.set_reference_asset_kind(asset_kind);
            panel.set_reference_filter(SharedString::new());
            panel.set_reference_collapsed_folders(string_model(Vec::new()));
            let snapshot = context.session().borrow().snapshot();
            sync_inspector_surfaces(&window, context.ui().floating_windows(), &snapshot);
        }
    });

    panel.on_reference_filter_changed({
        let context = context.clone();
        let weak = window.as_weak();
        move |value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            window
                .global::<InspectorContract>()
                .set_reference_filter(value);
            let snapshot = context.session().borrow().snapshot();
            sync_inspector_surfaces(&window, context.ui().floating_windows(), &snapshot);
        }
    });

    panel.on_reference_toggle_folder({
        let context = context.clone();
        let weak = window.as_weak();
        move |path| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let panel = window.global::<InspectorContract>();
            let path = path.to_string();
            let mut collapsed = id_vec(&panel.get_reference_collapsed_folders());
            if let Some(pos) = collapsed.iter().position(|existing| *existing == path) {
                collapsed.remove(pos);
            } else {
                collapsed.push(path);
            }
            panel.set_reference_collapsed_folders(string_model(collapsed));
            let snapshot = context.session().borrow().snapshot();
            sync_inspector_surfaces(&window, context.ui().floating_windows(), &snapshot);
        }
    });
}

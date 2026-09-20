use slint::ComponentHandle;

use super::action_surface::ActionSurface;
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
            context
                .session()
                .borrow_mut()
                .presentation_mut()
                .inspector
                .reference
                .open(kind.as_str(), asset_kind.as_str());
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
            context
                .session()
                .borrow_mut()
                .presentation_mut()
                .inspector
                .reference
                .tree
                .filter = value.to_string();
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
            context
                .session()
                .borrow_mut()
                .presentation_mut()
                .inspector
                .reference
                .tree
                .toggle(path.as_str());
            let snapshot = context.session().borrow().snapshot();
            sync_inspector_surfaces(&window, context.ui().floating_windows(), &snapshot);
        }
    });
}

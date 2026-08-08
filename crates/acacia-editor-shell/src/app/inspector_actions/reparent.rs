use slint::{ComponentHandle, SharedString};

use crate::EditorBridge;

use super::super::action_surface::ActionSurface;
use super::super::command_helpers::run_command;
use super::super::inspector_helpers::reparent_mark_status;
use super::super::ActionContext;

/// Mark/move-into is a two-step gesture, and the marked node is held on the main
/// bridge (`reparent-marked-node-id`, mirrored to every floating window and read
/// back by the hierarchy rows) rather than in installer-local state: the two
/// steps can be fired from different windows, so a per-installation `Rc` would
/// split into one copy per window and lose the mark between them.
pub(super) fn wire_inspector_reparent_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let panel = surface.global::<crate::WorldHierarchyContract>();

    panel.on_mark_reparent_source({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let (selected_id, selected_name) = {
                let session = context.session().borrow();
                let snapshot = session.snapshot();
                (snapshot.selected_node_id, snapshot.selected_node_name)
            };
            let bridge = window.global::<EditorBridge>();
            if selected_id.is_empty() {
                clear_reparent_mark(&bridge);
            } else {
                bridge.set_reparent_mark_status(SharedString::from(
                    reparent_mark_status(&selected_name).as_str(),
                ));
                bridge.set_reparent_marked_node_id(SharedString::from(selected_id.as_str()));
            }
        }
    });

    panel.on_move_into_selected({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            let source = bridge.get_reparent_marked_node_id().to_string();
            if source.is_empty() {
                return;
            }
            let target = context.session().borrow().snapshot().selected_node_id;
            if target.is_empty() {
                return;
            }
            run_command(&context, &window, move |session| {
                session.reparent_node(&source, Some(&target))
            });
            clear_reparent_mark(&window.global::<EditorBridge>());
        }
    });
}

fn clear_reparent_mark(bridge: &EditorBridge<'_>) {
    bridge.set_reparent_mark_status(SharedString::from(""));
    bridge.set_reparent_marked_node_id(SharedString::from(""));
}

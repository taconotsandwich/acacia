use slint::ComponentHandle;

use super::super::action_surface::ActionSurface;
use super::super::command_helpers::run_command;
use super::super::ActionContext;
use acacia_editor::session::InspectorNodeAction;

pub(super) fn wire_world_node_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let bridge = surface.global::<crate::EditorActions>();
    let panel = surface.global::<crate::WorldHierarchyContract>();
    let inspector = surface.global::<crate::InspectorContract>();

    panel.on_begin_node_rename({
        let context = context.clone();
        let weak = window.as_weak();
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            context.session().borrow_mut().begin_node_rename(&id);
            let snapshot = context.session().borrow().snapshot();
            super::super::surface_sync::sync_hierarchies_surfaces(
                &window,
                context.ui().floating_windows(),
                &snapshot,
            );
        }
    });
    panel.on_cancel_node_rename({
        let context = context.clone();
        let weak = window.as_weak();
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            context
                .session()
                .borrow_mut()
                .cancel_rename(acacia_editor::presentation::rename::RenameKind::Node, &id);
            let snapshot = context.session().borrow().snapshot();
            super::super::surface_sync::sync_hierarchies_surfaces(
                &window,
                context.ui().floating_windows(),
                &snapshot,
            );
        }
    });

    panel.on_rename_node({
        let context = context.clone();
        let weak = window.as_weak();
        move |id, name| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, |session| {
                session.finish_node_rename(id.as_str(), name.as_str())
            });
        }
    });

    bridge.on_create_node_preset({
        let context = context.clone();
        let weak = window.as_weak();
        move |key| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, |session| {
                acacia_editor_host::managed_editor::create_node_from_declaration(
                    session,
                    &context.managed_editor().borrow(),
                    key.as_str(),
                )
            });
        }
    });

    #[cfg(feature = "editor-package-acacia-rendering3d")]
    bridge.on_create_primitive_mesh_node({
        let context = context.clone();
        let weak = window.as_weak();
        move |shape| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, |session| {
                session.create_default_primitive_mesh_node(shape.as_str())
            });
        }
    });

    bridge.on_duplicate_node({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, |session| {
                session.duplicate_node_selection()
            });
        }
    });

    panel.on_save_node_asset({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, |session| {
                session.create_and_select_asset(acacia_editor::session::AssetCreation::SelectedNode)
            });
        }
    });

    inspector.on_apply_node_asset({
        let context = context.clone();
        let weak = window.as_weak();
        move |stamp| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, move |session| {
                session.act_on_inspector_node(stamp.as_str(), InspectorNodeAction::ApplyNodeAsset)
            });
        }
    });

    inspector.on_unpack_node_instance({
        let context = context.clone();
        let weak = window.as_weak();
        move |stamp| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, move |session| {
                session.act_on_inspector_node(stamp.as_str(), InspectorNodeAction::UnpackNodeAsset)
            });
        }
    });

    bridge.on_delete_node({
        let context = context.clone();
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, |session| session.delete_node_selection());
        }
    });

    inspector.on_set_node_active({
        let context = context.clone();
        let weak = window.as_weak();
        move |stamp, active| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&context, &window, |session| {
                session
                    .act_on_inspector_node(stamp.as_str(), InspectorNodeAction::SetActive(active))
            });
        }
    });
}

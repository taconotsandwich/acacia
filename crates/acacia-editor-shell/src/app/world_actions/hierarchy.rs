use acacia_editor::state::DropPosition;
use acacia_editor::{
    presentation::tree_drag::TreeDrop,
    session::{EditorCommandResult, EditorSession},
};
use slint::ComponentHandle;
use std::{cell::RefCell, rc::Rc};

use crate::{MainWindow, WorldHierarchyContract};

use super::super::action_surface::ActionSurface;
use super::super::command_helpers::run_command;
use super::super::surface_sync::sync_hierarchies_surfaces;
use super::super::viewport_surfaces::set_viewport_context_kind_surfaces;
use super::super::ActionContext;

pub(super) fn wire_world_hierarchy_actions(surface: ActionSurface<'_>, context: &ActionContext) {
    let window = surface.main_window();
    let actions = surface.global::<crate::EditorActions>();
    let panel = surface.global::<WorldHierarchyContract>();

    actions.on_select_node({
        let context = context.clone();
        let weak = window.as_weak();
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            set_viewport_context_kind_surfaces(&window, context.ui().floating_windows(), "world");
            let id = id.to_string();
            run_command(&context, &window, move |session| session.select_node(&id));
        }
    });

    // Right-click selection for the row context menu (Unity-parity). If the
    // clicked row is already part of the multi-selection, preserve the set and
    // only move the active node onto the clicked row (clicked id first, remaining
    // members after): the count stays >1 so Rename / Save as Node Asset stay
    // correctly disabled, Duplicate/Delete keep acting on the whole set, and every
    // single-target menu action (Create Child Node dimension gating, Mark for
    // Reparent, the inspector) points at the row actually clicked. If it is not a
    // member, replace the selection with that one row (today's plain select).
    panel.on_select_node_for_context({
        let context = context.clone();
        let weak = window.as_weak();
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            set_viewport_context_kind_surfaces(&window, context.ui().floating_windows(), "world");
            let id = id.to_string();
            run_command(&context, &window, move |session| {
                session.select_node_for_context(&id)
            });
        }
    });

    panel.on_select_node_at({
        let context = context.clone();
        let weak = window.as_weak();
        move |id, additive, range| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            set_viewport_context_kind_surfaces(&window, context.ui().floating_windows(), "world");
            let id = id.to_string();
            run_command(&context, &window, move |session| {
                session.select_hierarchy_row(&id, additive, range)
            });
        }
    });

    panel.on_toggle_expand({
        let context = context.clone();
        let weak = window.as_weak();
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            set_viewport_context_kind_surfaces(&window, context.ui().floating_windows(), "world");
            context
                .session()
                .borrow_mut()
                .presentation_mut()
                .hierarchy
                .toggle(id.as_str());
            let snapshot = context.session().borrow().snapshot();
            sync_hierarchies_surfaces(&window, context.ui().floating_windows(), &snapshot);
        }
    });

    install_drop_node_dispatch(surface, Rc::clone(context.session()), {
        let context = context.clone();
        move |window, result, _drop| {
            super::super::apply_refresh(window, &context, &result.refresh_hints);
        }
    });

    panel.on_world_hierarchy_filter_changed({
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
                .hierarchy
                .filter = value.to_string();
            set_viewport_context_kind_surfaces(&window, context.ui().floating_windows(), "world");
            let snapshot = context.session().borrow().snapshot();
            sync_hierarchies_surfaces(&window, context.ui().floating_windows(), &snapshot);
        }
    });
}

/// Wire native drag capture to the shared session gesture. Row identities and
/// document validation are resolved by the session before the result is painted.
pub(in crate::app) fn install_drop_node_dispatch(
    surface: ActionSurface<'_>,
    session: Rc<RefCell<EditorSession>>,
    dispatch: impl Fn(&MainWindow, EditorCommandResult, Option<TreeDrop>) + 'static,
) {
    let panel = surface.global::<WorldHierarchyContract>();
    panel.on_begin_node_drag({
        let session = Rc::clone(&session);
        move |source| session.borrow_mut().begin_hierarchy_drag(source.as_str())
    });
    panel.on_cancel_node_drag({
        let session = Rc::clone(&session);
        move || session.borrow_mut().cancel_hierarchy_drag()
    });
    let own_surface = surface.handle();
    let weak = surface.main_window().as_weak();
    panel.on_drop_node(move |target_index, zone| {
        own_surface.clear_tree_drag();
        let Some(window) = weak.upgrade() else {
            return;
        };
        let position = match zone {
            0 => DropPosition::Before,
            2 => DropPosition::After,
            _ => DropPosition::Inside,
        };
        let (result, drop) = session
            .borrow_mut()
            .finish_hierarchy_drag(target_index, position);
        dispatch(&window, result, drop);
    });
}

use acacia_editor::state::DropPosition;
use slint::{ComponentHandle, Model, SharedString};

use crate::{MainWindow, WorldHierarchyContract};

use super::super::action_surface::ActionSurface;
use super::super::command_helpers::run_command;
use super::super::model_helpers::{id_vec, string_model};
use super::super::selection_helpers::{active_after_selection, compute_selection};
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
            let selected = context.session().borrow().snapshot().selected_node_ids;
            if selected.iter().any(|node_id| node_id == &id) {
                let mut ordered = vec![id.clone()];
                ordered.extend(selected.into_iter().filter(|node_id| node_id != &id));
                run_command(&context, &window, move |session| {
                    session.select_nodes(&ordered)
                });
            } else {
                run_command(&context, &window, move |session| session.select_node(&id));
            }
        }
    });

    panel.on_select_node_at({
        let context = context.clone();
        let weak = window.as_weak();
        move |id, additive, range| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let panel = window.global::<WorldHierarchyContract>();
            set_viewport_context_kind_surfaces(&window, context.ui().floating_windows(), "world");
            let id = id.to_string();
            // The multi-selection set is session-authoritative; read the base set
            // from the same snapshot that carries the active node.
            let base = context.session().borrow().snapshot().selected_node_ids;
            let visible = panel
                .get_world_hierarchy_rows()
                .iter()
                .map(|row| row.id.to_string())
                .collect::<Vec<_>>();
            let anchor = panel.get_world_hierarchy_anchor_id().to_string();
            let next = compute_selection(&id, additive, range, &anchor, &base, &visible);
            if !range {
                panel.set_world_hierarchy_anchor_id(SharedString::from(id.as_str()));
            }
            let next_active = active_after_selection(&next, &id);
            let mut ordered = vec![next_active.clone()];
            ordered.extend(next.into_iter().filter(|node_id| node_id != &next_active));
            run_command(&context, &window, move |session| {
                session.select_nodes(&ordered)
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
            let panel = window.global::<WorldHierarchyContract>();
            let id = id.to_string();
            let mut collapsed = id_vec(&panel.get_world_hierarchy_collapsed());
            if let Some(pos) = collapsed.iter().position(|existing| *existing == id) {
                collapsed.remove(pos);
            } else {
                collapsed.push(id);
            }
            panel.set_world_hierarchy_collapsed(string_model(collapsed));
            let snapshot = context.session().borrow().snapshot();
            sync_hierarchies_surfaces(&window, context.ui().floating_windows(), &snapshot);
        }
    });

    install_drop_node_dispatch(surface, {
        let context = context.clone();
        move |window, source_id, target_id, position| {
            run_command(&context, window, move |session| {
                session.move_node(&source_id, &target_id, position)
            });
        }
    });

    panel.on_world_hierarchy_filter_changed({
        let context = context.clone();
        let weak = window.as_weak();
        move |value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            window
                .global::<WorldHierarchyContract>()
                .set_world_hierarchy_filter(value);
            set_viewport_context_kind_surfaces(&window, context.ui().floating_windows(), "world");
            let snapshot = context.session().borrow().snapshot();
            sync_hierarchies_surfaces(&window, context.ui().floating_windows(), &snapshot);
        }
    });
}

/// Install the generated Slint hierarchy-drop callback onto a typed editor
/// command dispatcher. This is plumbing under `wire_world_hierarchy_actions`,
/// the installer that derives the dispatcher from the shared `ActionContext`;
/// keeping the row-index and drop-zone translation context-free at this
/// boundary lets the production shell and its headless callback test cross the
/// same ABI.
pub(in crate::app) fn install_drop_node_dispatch(
    surface: ActionSurface<'_>,
    dispatch: impl Fn(&MainWindow, String, String, DropPosition) + 'static,
) {
    let panel = surface.global::<WorldHierarchyContract>();
    panel.on_drop_node({
        let weak = surface.main_window().as_weak();
        move |source_id, target_index, zone| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let panel = window.global::<WorldHierarchyContract>();
            panel.set_world_hierarchy_drag_active(false);
            let Some(target) = panel
                .get_world_hierarchy_rows()
                .row_data(target_index.max(0) as usize)
            else {
                return;
            };
            let position = match zone {
                0 => DropPosition::Before,
                2 => DropPosition::After,
                _ => DropPosition::Inside,
            };
            dispatch(
                &window,
                source_id.to_string(),
                target.id.to_string(),
                position,
            );
        }
    });
}

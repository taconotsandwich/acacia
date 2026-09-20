//! Stable-id Graph panel actions.
//!
//! The host owns graph gestures. Every committed edit is a
//! single editor-session transaction, which updates `.acaciadata`, journals the
//! exact bytes, and recompiles through the domain importer.

use slint::{ComponentHandle, SharedString};

use crate::{EditorBridge, GraphContract};

use super::action_surface::ActionSurface;
use super::command_helpers::run_command;
use super::ActionContext;

pub(super) fn wire_graph_actions(surface: ActionSurface<'_>, actions: &ActionContext) {
    super::graph_gestures::wire_graph_gestures(surface, actions);
    menus::wire_menus(surface, actions);
    let window = surface.main_window();
    let bridge = surface.global::<EditorBridge>();
    let graph = surface.global::<GraphContract>();

    graph.on_graph_set_snap_enabled({
        let weak = window.as_weak();
        let actions = actions.clone();
        move |enabled| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            actions.graph_surface().set_snap_enabled(enabled);
            super::graph_surface::sync_graph_view(
                &window,
                actions.ui().floating_windows(),
                actions.graph_surface(),
            );
        }
    });
    graph.on_graph_set_minimap_visible({
        let weak = window.as_weak();
        let actions = actions.clone();
        move |visible| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            actions.graph_surface().set_minimap_visible(visible);
            super::graph_surface::sync_graph_view(
                &window,
                actions.ui().floating_windows(),
                actions.graph_surface(),
            );
        }
    });
    graph.on_graph_clear_pending_port({
        let weak = window.as_weak();
        let actions = actions.clone();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            actions.graph_surface().clear_pending_port();
            super::graph_surface::sync_graph_view(
                &window,
                actions.ui().floating_windows(),
                actions.graph_surface(),
            );
        }
    });
    graph.on_graph_select_port({
        let weak = window.as_weak();
        let actions = actions.clone();
        move |port| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&actions, &window, |session| {
                actions.graph_surface().select_port(session, &port)
            });
        }
    });

    graph.on_graph_select_element({
        let weak = window.as_weak();
        let actions = actions.clone();
        move |kind, id, additive| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&actions, &window, |session| {
                session.select_graph_element_by_id(kind.as_str(), id.as_str(), additive)
            });
        }
    });

    graph.on_graph_select_all({
        let weak = window.as_weak();
        let actions = actions.clone();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let elements = actions.graph_surface().selectable_elements();
            run_command(&actions, &window, |session| {
                session.select_graph_elements(elements, false)
            });
        }
    });

    graph.on_graph_delete_selection({
        let weak = window.as_weak();
        let actions = actions.clone();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&actions, &window, |session| {
                session.delete_selected_graph_elements().0
            });
        }
    });

    graph.on_graph_hit_test({
        let handle = surface.handle();
        let actions = actions.clone();
        move |x, y| {
            // Transient hover query only: read the last projection's geometry and
            // publish the classification. No session borrow, no committed edit, no
            // reprojection, so this is safe to fire on every idle pointer move.
            let hit = actions.graph_surface().hit_at([x, y]);
            handle.with_graph(|graph| {
                graph.set_graph_hover_kind(SharedString::from(hit.kind));
                graph.set_graph_hover_id(SharedString::from(hit.id.as_str()));
                graph.set_graph_hovered_wire_id(SharedString::from(if hit.kind == "edge" {
                    hit.id.as_str()
                } else {
                    ""
                }));
            });
        }
    });

    graph.on_graph_set_viewport({
        let weak = window.as_weak();
        let actions = actions.clone();
        move |x, y, zoom| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&actions, &window, |session| {
                session.set_graph_viewport([x, y], zoom)
            });
        }
    });

    graph.on_graph_frame_selection({
        let weak = window.as_weak();
        let handle = surface.handle();
        let actions = actions.clone();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let Some(viewport_size) = handle.graph_viewport_size() else {
                return;
            };
            run_command(&actions, &window, |session| {
                actions
                    .graph_surface()
                    .frame_selection(session, viewport_size)
            });
        }
    });

    bridge.on_graph_copy({
        let weak = window.as_weak();
        let actions = actions.clone();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            // Pure capture: no document change, no undo entry. Copy the selection,
            // then publish the clipboard state so Paste enables immediately.
            run_command(&actions, &window, |session| session.copy_graph_selection());
        }
    });

    bridge.on_graph_paste({
        let weak = window.as_weak();
        let actions = actions.clone();
        move |sx, sy| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&actions, &window, |session| {
                actions.graph_surface().paste_at(session, [sx, sy])
            });
        }
    });

    bridge.on_graph_duplicate({
        let weak = window.as_weak();
        let actions = actions.clone();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            // Duplicate uses a fixed [40,40] nudge and preserves the clipboard.
            run_command(&actions, &window, |session| {
                actions.graph_surface().duplicate(session)
            });
        }
    });

    graph.on_graph_commit_property({
        let weak = window.as_weak();
        let actions = actions.clone();
        move |node, property, component, text| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            // Route by component sign to the two by-text setters. One command per
            // commit, reprojecting through the shared refresh like every sibling
            // handler.
            run_command(&actions, &window, |session| {
                acacia_editor_host::graph_surface::commands::commit_property(
                    session,
                    node.as_str(),
                    property.as_str(),
                    component,
                    text.as_str(),
                )
            });
        }
    });
}

mod menus;

//! Stable-id Graph panel actions.
//!
//! The Slint surface owns only gesture preview state. Every committed edit is a
//! single editor-session transaction, which updates `.acaciadata`, journals the
//! exact bytes, and recompiles through the domain importer.

use acacia_editor::session::{EditorCommandResult, EditorSession};
use slint::{ComponentHandle, SharedString};

use crate::{EditorBridge, GraphContract};

use super::action_surface::ActionSurface;
use super::command_helpers::run_command;
use super::graph_surface::{graph_guide_rows, open_graph_enum_popover, refresh_graph_create_rows};
use super::ActionContext;

pub(super) fn wire_graph_actions(surface: ActionSurface<'_>, actions: &ActionContext) {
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
            actions.ui().graph_surface().set_snap_enabled(enabled);
            super::graph_surface::sync_graph_view(
                &window,
                actions.ui().floating_windows(),
                actions.ui().graph_surface(),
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
            actions.ui().graph_surface().set_minimap_visible(visible);
            super::graph_surface::sync_graph_view(
                &window,
                actions.ui().floating_windows(),
                actions.ui().graph_surface(),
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
            actions.ui().graph_surface().clear_pending_port();
            super::graph_surface::sync_graph_view(
                &window,
                actions.ui().floating_windows(),
                actions.ui().graph_surface(),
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
                actions.ui().graph_surface().select_port(session, &port)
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

    graph.on_graph_marquee_select({
        let weak = window.as_weak();
        let actions = actions.clone();
        move |x, y, w, h, additive| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            // Classify the band against the graph surface state's last projection
            // first (a pure query with no session borrow), then commit the selection
            // in one transaction. This fires on RELEASE only, so committing here
            // never disturbs the capture invariant.
            let elements =
                actions
                    .ui()
                    .graph_surface()
                    .elements_in_rect(crate::graph_projection::GraphRect {
                        x,
                        y,
                        width: w,
                        height: h,
                    });
            run_command(&actions, &window, |session| {
                session.select_graph_elements(elements, additive)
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
            let elements = actions.ui().graph_surface().selectable_elements();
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

    graph.on_graph_create_node({
        let weak = window.as_weak();
        let actions = actions.clone();
        move |kind, x, y| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&actions, &window, |session| {
                session.create_graph_node(kind.as_str(), x, y).0
            });
        }
    });

    graph.on_graph_create_filter_changed({
        let weak = window.as_weak();
        let actions = actions.clone();
        move |value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            // Transient popover re-projection: store the new search text and re-rank
            // the cached source options into the popover row model. No session
            // borrow, no command, no reprojection -- the create itself still commits
            // only through graph-create-node, so this never disturbs the capture
            // invariant (the same discipline as graph-hit-test / graph-drag-preview).
            let graph = window.global::<GraphContract>();
            graph.set_graph_create_filter(value);
            refresh_graph_create_rows(actions.ui().graph_surface(), &graph);
        }
    });

    graph.on_graph_move_node({
        let weak = window.as_weak();
        let actions = actions.clone();
        move |id, x, y| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&actions, &window, |session| {
                let (result, _) = session.move_graph_node(id.as_str(), x, y);
                if result.is_success() {
                    let _ = session.select_graph_element_by_id("node", id.as_str(), false);
                }
                result
            });
        }
    });

    graph.on_graph_drag_preview({
        let weak = window.as_weak();
        let actions = actions.clone();
        move |id, x, y| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            // Transient drag preview: resolve grid + alignment snapping against the
            // last projection's geometry and publish the snapped authored position
            // plus the alignment guides. No session borrow, no committed edit, no
            // reprojection -- like graph-hit-test this stays non-committing so the
            // drag TouchArea keeps its pointer capture. The move itself is committed
            // by graph-move-node on release.
            let snap = actions.ui().graph_surface().drag_snap(id.as_str(), [x, y]);
            let graph = window.global::<GraphContract>();
            // The snap is computed in surface space; convert to authored (pre-origin)
            // coords, the space graph-move-node and the drag overlay both expect.
            graph.set_graph_snap_authored_x(snap.position[0] - graph.get_graph_origin_x());
            graph.set_graph_snap_authored_y(snap.position[1] - graph.get_graph_origin_y());
            graph.set_graph_guide_rows(graph_guide_rows(&snap.guides));
        }
    });

    graph.on_graph_connect_ports({
        let weak = window.as_weak();
        let actions = actions.clone();
        move |from, to| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&actions, &window, |session| {
                session.connect_graph_ports(from.as_str(), to.as_str()).0
            });
        }
    });

    graph.on_graph_disconnect_edge({
        let weak = window.as_weak();
        let actions = actions.clone();
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&actions, &window, |session| {
                session.disconnect_graph_edge(id.as_str()).0
            });
        }
    });

    graph.on_graph_node_disconnect_all({
        let weak = window.as_weak();
        let actions = actions.clone();
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&actions, &window, |session| {
                session.disconnect_graph_node_edges(id.as_str()).0
            });
        }
    });

    graph.on_graph_port_disconnect({
        let weak = window.as_weak();
        let actions = actions.clone();
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&actions, &window, |session| {
                session.disconnect_graph_port_edges(id.as_str()).0
            });
        }
    });

    graph.on_graph_hit_test({
        let weak = window.as_weak();
        let actions = actions.clone();
        move |x, y| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            // Transient hover query only: read the last projection's geometry and
            // publish the classification. No session borrow, no committed edit, no
            // reprojection, so this is safe to fire on every idle pointer move.
            let hit = actions.ui().graph_surface().hit_at([x, y]);
            let graph = window.global::<GraphContract>();
            graph.set_graph_hover_kind(SharedString::from(hit.kind));
            graph.set_graph_hover_id(SharedString::from(hit.id.as_str()));
            graph.set_graph_hovered_wire_id(SharedString::from(if hit.kind == "edge" {
                hit.id.as_str()
            } else {
                ""
            }));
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
        let actions = actions.clone();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            let graph = window.global::<GraphContract>();
            let viewport_size = [bridge.get_graph_px_width(), bridge.get_graph_px_height()];
            let projection_origin = [graph.get_graph_origin_x(), graph.get_graph_origin_y()];
            run_command(&actions, &window, |session| {
                session.frame_graph_selection_in_viewport(viewport_size, projection_origin)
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
            let has = actions.session().borrow().has_graph_clipboard();
            window
                .global::<EditorBridge>()
                .set_graph_clipboard_has_fragment(has);
        }
    });

    bridge.on_graph_paste({
        let weak = window.as_weak();
        let actions = actions.clone();
        move |sx, sy| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let graph = window.global::<GraphContract>();
            // The target is a SURFACE-space point; the document stores authored
            // (pre-origin) positions, so convert, then derive the offset that lands
            // the fragment's bounding-box top-left at that point (document rule).
            let authored = [
                sx - graph.get_graph_origin_x(),
                sy - graph.get_graph_origin_y(),
            ];
            let offset = match actions.session().borrow().graph_clipboard_bounds() {
                Some(bounds) => [authored[0] - bounds[0], authored[1] - bounds[1]],
                // A geometry-less fragment (e.g. variables only) has no anchor to
                // align; paste it verbatim. An empty clipboard no-ops in-session.
                None => [0.0, 0.0],
            };
            run_command(&actions, &window, |session| {
                session.paste_graph_clipboard(offset).0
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
            // A duplicate is always a fixed [40,40] nudge and never disturbs the
            // stored clipboard (the session builds a LOCAL fragment). Re-publish the
            // clipboard state afterwards so the prop can never drift from session
            // truth across an edit.
            run_command(&actions, &window, |session| {
                session.duplicate_graph_selection([40.0, 40.0]).0
            });
            let has = actions.session().borrow().has_graph_clipboard();
            window
                .global::<EditorBridge>()
                .set_graph_clipboard_has_fragment(has);
        }
    });

    graph.on_graph_enum_field_select({
        let weak = window.as_weak();
        let actions = actions.clone();
        move |value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let graph = window.global::<GraphContract>();
            let node = graph.get_graph_enum_field_node().to_string();
            let property = graph.get_graph_enum_field_property().to_string();
            // Close the transient popover before committing: the commit reprojects
            // the surface, and leaving the dropdown open would float it over stale
            // geometry. The commit itself reuses the existing by-text property
            // setter (no new committing session method), exactly once per select.
            graph.set_graph_enum_field_open(false);
            // Closing tears down the popover's enum-nav FocusScope (its keyboard
            // focus holder) with window focus parked on nothing, killing the canvas
            // F/Space/Delete keys until the next click. Re-home the window root here
            // so BOTH close routes through this handler -- a row click and the
            // keyboard Enter path -- restore focus, the Rust twin of the Slint
            // scrim/Escape close sites' focus-window-root() calls. The enum popover
            // is main-owned transient state (never mirrored to floating windows),
            // so the main window's root is always the correct target.
            window.invoke_give_root_focus();
            run_command(&actions, &window, |session| {
                session
                    .set_graph_node_property_by_text(&node, &property, value.as_str())
                    .0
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
                commit_graph_property_by_component(
                    session,
                    node.as_str(),
                    property.as_str(),
                    component,
                    text.as_str(),
                )
            });
        }
    });

    graph.on_graph_open_enum({
        let weak = window.as_weak();
        let actions = actions.clone();
        move |node, property, surface_x, surface_y| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            // Query the pure, read-only option set and open the dropdown at the button's
            // bottom-left surface point. An empty option set (non-enum or unknown id)
            // never opens, so a stray click is inert. No command, no reprojection --
            // the single committed transaction is the row select that follows.
            let options = actions
                .session()
                .borrow()
                .graph_node_property_options(node.as_str(), property.as_str());
            if !options.is_empty() {
                open_graph_enum_popover(
                    &window.global::<GraphContract>(),
                    node.as_str(),
                    property.as_str(),
                    [surface_x, surface_y],
                    &options,
                );
            }
        }
    });
}

/// Route a graph node-property commit by component sign: a negative `component` is
/// a whole-value edit (`set_graph_node_property_by_text`, for scalar / text / bool
/// / slider / enum controls), a non-negative `component` targets that channel of a
/// multi-component value (`set_graph_node_property_component_by_text`, for vector /
/// color channels). Drives the native property-row commit callback.
pub(super) fn commit_graph_property_by_component(
    session: &mut EditorSession,
    node: &str,
    property: &str,
    component: i32,
    text: &str,
) -> EditorCommandResult {
    if component < 0 {
        session
            .set_graph_node_property_by_text(node, property, text)
            .0
    } else {
        session
            .set_graph_node_property_component_by_text(node, property, component as usize, text)
            .0
    }
}

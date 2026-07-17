//! Stable-id Graph panel actions.
//!
//! The Slint surface owns only gesture preview state. Every committed edit is a
//! single editor-service transaction, which updates `.acaciadata`, journals the
//! exact bytes, and recompiles through the domain importer.

use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor::service::{EditorCommandResult, EditorService};
use slint::{ComponentHandle, SharedString};

use crate::{EditorBridge, MainWindow};

use super::command_helpers::run_command;
use super::graph_surface::{
    dispatch_graph_html_key, dispatch_graph_html_pointer, graph_drag_snap_surface,
    graph_elements_in_rect_surface, graph_guide_rows, graph_hit_at_surface,
    open_graph_enum_popover, refresh_graph_create_rows,
};

pub(super) fn wire_graph_actions(window: &MainWindow, host: &Rc<RefCell<EditorHost>>) {
    let bridge = window.global::<EditorBridge>();

    bridge.on_graph_select_element({
        let weak = window.as_weak();
        let host = Rc::clone(host);
        move |kind, id, additive| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, |service| {
                service.select_graph_element_by_id(kind.as_str(), id.as_str(), additive)
            });
        }
    });

    bridge.on_graph_marquee_select({
        let weak = window.as_weak();
        let host = Rc::clone(host);
        move |x, y, w, h, additive| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            // Classify the band against the last projection's geometry first
            // (pure thread-local query, no borrow), then commit the set selection
            // in one transaction. This fires on RELEASE only, so committing here
            // never disturbs the capture invariant.
            let elements = graph_elements_in_rect_surface(x, y, w, h);
            run_command(&host, &window, |service| {
                service.select_graph_elements(elements, additive)
            });
        }
    });

    bridge.on_graph_delete_selection({
        let weak = window.as_weak();
        let host = Rc::clone(host);
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, |service| {
                service.delete_selected_graph_elements().0
            });
        }
    });

    bridge.on_graph_create_node({
        let weak = window.as_weak();
        let host = Rc::clone(host);
        move |kind, x, y| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, |service| {
                service.create_graph_node(kind.as_str(), x, y).0
            });
        }
    });

    bridge.on_graph_create_filter_changed({
        let weak = window.as_weak();
        move |value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            // Transient popover re-projection: store the new search text and re-rank
            // the cached source options into the popover row model. No service
            // borrow, no command, no reprojection -- the create itself still commits
            // only through graph-create-node, so this never disturbs the capture
            // invariant (the same discipline as graph-hit-test / graph-drag-preview).
            let bridge = window.global::<EditorBridge>();
            bridge.set_graph_create_filter(value);
            refresh_graph_create_rows(&bridge);
        }
    });

    bridge.on_graph_move_node({
        let weak = window.as_weak();
        let host = Rc::clone(host);
        move |id, x, y| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, |service| {
                let (result, _) = service.move_graph_node(id.as_str(), x, y);
                if result.is_success() {
                    let _ = service.select_graph_element_by_id("node", id.as_str(), false);
                }
                result
            });
        }
    });

    bridge.on_graph_drag_preview({
        let weak = window.as_weak();
        move |id, x, y| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            // Transient drag preview: resolve grid + alignment snapping against the
            // last projection's geometry and publish the snapped authored position
            // plus the alignment guides. No service borrow, no committed edit, no
            // reprojection -- like graph-hit-test this stays non-committing so the
            // drag TouchArea keeps its pointer capture. The move itself is committed
            // by graph-move-node on release.
            let snap = graph_drag_snap_surface(id.as_str(), [x, y]);
            let bridge = window.global::<EditorBridge>();
            // The snap is computed in surface space; convert to authored (pre-origin)
            // coords, the space graph-move-node and the drag overlay both expect.
            bridge.set_graph_snap_authored_x(snap.position[0] - bridge.get_graph_origin_x());
            bridge.set_graph_snap_authored_y(snap.position[1] - bridge.get_graph_origin_y());
            bridge.set_graph_guide_rows(graph_guide_rows(&snap.guides));
        }
    });

    bridge.on_graph_connect_ports({
        let weak = window.as_weak();
        let host = Rc::clone(host);
        move |from, to| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, |service| {
                service.connect_graph_ports(from.as_str(), to.as_str()).0
            });
        }
    });

    bridge.on_graph_disconnect_edge({
        let weak = window.as_weak();
        let host = Rc::clone(host);
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, |service| {
                service.disconnect_graph_edge(id.as_str()).0
            });
        }
    });

    bridge.on_graph_node_disconnect_all({
        let weak = window.as_weak();
        let host = Rc::clone(host);
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, |service| {
                service.disconnect_graph_node_edges(id.as_str()).0
            });
        }
    });

    bridge.on_graph_port_disconnect({
        let weak = window.as_weak();
        let host = Rc::clone(host);
        move |id| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, |service| {
                service.disconnect_graph_port_edges(id.as_str()).0
            });
        }
    });

    bridge.on_graph_hit_test({
        let weak = window.as_weak();
        move |x, y| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            // Transient hover query only: read the last projection's geometry and
            // publish the classification. No service borrow, no committed edit, no
            // reprojection, so this is safe to fire on every idle pointer move.
            let hit = graph_hit_at_surface([x, y]);
            let bridge = window.global::<EditorBridge>();
            bridge.set_graph_hover_kind(SharedString::from(hit.kind));
            bridge.set_graph_hover_id(SharedString::from(hit.id.as_str()));
            bridge.set_graph_hovered_wire_id(SharedString::from(if hit.kind == "edge" {
                hit.id.as_str()
            } else {
                ""
            }));
        }
    });

    bridge.on_graph_set_viewport({
        let weak = window.as_weak();
        let host = Rc::clone(host);
        move |x, y, zoom| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            run_command(&host, &window, |service| {
                service.set_graph_viewport([x, y], zoom)
            });
        }
    });

    bridge.on_graph_frame_selection({
        let weak = window.as_weak();
        let host = Rc::clone(host);
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            let viewport_size = [bridge.get_graph_px_width(), bridge.get_graph_px_height()];
            let projection_origin = [bridge.get_graph_origin_x(), bridge.get_graph_origin_y()];
            run_command(&host, &window, |service| {
                service.frame_graph_selection_in_viewport(viewport_size, projection_origin)
            });
        }
    });

    bridge.on_graph_copy({
        let weak = window.as_weak();
        let host = Rc::clone(host);
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            // Pure capture: no document change, no undo entry. Copy the selection,
            // then publish the clipboard state so Paste enables immediately.
            run_command(&host, &window, |service| service.copy_graph_selection());
            let has = host.borrow().service().has_graph_clipboard();
            window
                .global::<EditorBridge>()
                .set_graph_clipboard_has_fragment(has);
        }
    });

    bridge.on_graph_paste({
        let weak = window.as_weak();
        let host = Rc::clone(host);
        move |sx, sy| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            // The target is a SURFACE-space point; the document stores authored
            // (pre-origin) positions, so convert, then derive the offset that lands
            // the fragment's bounding-box top-left at that point (document rule).
            let authored = [
                sx - bridge.get_graph_origin_x(),
                sy - bridge.get_graph_origin_y(),
            ];
            let offset = match host.borrow().service().graph_clipboard_bounds() {
                Some(bounds) => [authored[0] - bounds[0], authored[1] - bounds[1]],
                // A geometry-less fragment (e.g. variables only) has no anchor to
                // align; paste it verbatim. An empty clipboard no-ops in-service.
                None => [0.0, 0.0],
            };
            run_command(&host, &window, |service| {
                service.paste_graph_clipboard(offset).0
            });
        }
    });

    bridge.on_graph_duplicate({
        let weak = window.as_weak();
        let host = Rc::clone(host);
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            // A duplicate is always a fixed [40,40] nudge and never disturbs the
            // stored clipboard (the service builds a LOCAL fragment). Re-publish the
            // clipboard state afterwards so the prop can never drift from service
            // truth across an edit.
            run_command(&host, &window, |service| {
                service.duplicate_graph_selection([40.0, 40.0]).0
            });
            let has = host.borrow().service().has_graph_clipboard();
            window
                .global::<EditorBridge>()
                .set_graph_clipboard_has_fragment(has);
        }
    });

    bridge.on_graph_html_pointer({
        let weak = window.as_weak();
        let host = Rc::clone(host);
        move |kind, x, y, held| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let interaction = dispatch_graph_html_pointer(kind.as_str(), [x, y], held);
            window
                .global::<EditorBridge>()
                .set_graph_html_text_focused(interaction.text_focused);
            if !interaction.clicked {
                return;
            }

            if interaction.text_focused {
                // A text input keeps its transient DOM focus/value until Enter;
                // committing the unchanged click value here would reproject the
                // document immediately and destroy its caret.
                return;
            }
            if interaction.enum_field {
                // An enum field is a non-committing raster button: instead of
                // writing a value, query the (pure, read-only) option set and open
                // the dropdown anchored at the field. An empty option set (non-enum
                // or unknown id) simply never opens -- so a stray click is inert.
                if let (Some(node), Some(property)) = (
                    interaction.node_id.as_deref(),
                    interaction.property.as_deref(),
                ) {
                    let options = host
                        .borrow()
                        .service()
                        .graph_node_property_options(node, property);
                    if !options.is_empty() {
                        let anchor = enum_field_anchor(&window, interaction.field_rect, [x, y]);
                        open_graph_enum_popover(
                            &window.global::<EditorBridge>(),
                            node,
                            property,
                            anchor,
                            &options,
                        );
                    }
                }
                return;
            }
            if let (Some(node), Some(property), Some(value)) = (
                interaction.node_id.as_deref(),
                interaction.property.as_deref(),
                interaction.value.as_deref(),
            ) {
                // Encode the raster's optional component in the native sign
                // convention (`None` -> -1 whole value) and route through the shared
                // setter, so the raster and native commit paths are one code path.
                let component = interaction
                    .component
                    .map_or(-1, |component| component as i32);
                run_command(&host, &window, |service| {
                    commit_graph_property_by_component(service, node, property, component, value)
                });
                return;
            }
            if let (Some(role), Some(id)) = (
                interaction.target_role.as_deref(),
                interaction.target_id.as_deref(),
            ) {
                // A raster target select honours the shift modifier captured at
                // release, so shift+click on a node body unions like the header
                // handle. An empty target still clears (additive is meaningless).
                let additive = window
                    .global::<EditorBridge>()
                    .get_graph_html_select_additive();
                run_command(&host, &window, |service| {
                    service.select_graph_element_by_id(role, id, additive)
                });
            } else {
                run_command(&host, &window, |service| {
                    service.select_graph_element_by_id("", "", false)
                });
            }
        }
    });

    bridge.on_graph_html_key({
        let weak = window.as_weak();
        let host = Rc::clone(host);
        move |key| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let interaction = dispatch_graph_html_key(key.as_str());
            window
                .global::<EditorBridge>()
                .set_graph_html_text_focused(interaction.text_focused);
            if !matches!(key.as_str(), "\n" | "\r" | "Enter" | "Return") {
                return;
            }
            if let (Some(node), Some(property), Some(value)) = (
                interaction.node_id.as_deref(),
                interaction.property.as_deref(),
                interaction.value.as_deref(),
            ) {
                let component = interaction
                    .component
                    .map_or(-1, |component| component as i32);
                run_command(&host, &window, |service| {
                    commit_graph_property_by_component(service, node, property, component, value)
                });
            }
        }
    });

    bridge.on_graph_enum_field_select({
        let weak = window.as_weak();
        let host = Rc::clone(host);
        move |value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            let node = bridge.get_graph_enum_field_node().to_string();
            let property = bridge.get_graph_enum_field_property().to_string();
            // Close the transient popover before committing: the commit reprojects
            // the surface, and leaving the dropdown open would float it over stale
            // geometry. The commit itself reuses the existing by-text property
            // setter (no new committing service method), exactly once per select.
            bridge.set_graph_enum_field_open(false);
            // Closing tears down the popover's enum-nav FocusScope (its keyboard
            // focus holder) with window focus parked on nothing, killing the canvas
            // F/Space/Delete keys until the next click. Re-home the window root here
            // so BOTH close routes through this handler -- a row click and the
            // keyboard Enter path -- restore focus, the Rust twin of the Slint
            // scrim/Escape close sites' focus-window-root() calls. The enum popover
            // is main-owned transient state (never mirrored to floating windows),
            // so the main window's root is always the correct target.
            window.invoke_give_root_focus();
            run_command(&host, &window, |service| {
                service
                    .set_graph_node_property_by_text(&node, &property, value.as_str())
                    .0
            });
        }
    });

    bridge.on_graph_commit_property({
        let weak = window.as_weak();
        let host = Rc::clone(host);
        move |node, property, component, text| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            // Route by component sign to the two by-text setters -- the identical
            // pair the raster html-pointer/-key commit branches drive, so the native
            // and raster worlds land the same transaction. One command per commit,
            // reprojecting through the shared refresh like every sibling handler.
            run_command(&host, &window, |service| {
                commit_graph_property_by_component(
                    service,
                    node.as_str(),
                    property.as_str(),
                    component,
                    text.as_str(),
                )
            });
        }
    });

    bridge.on_graph_open_enum({
        let weak = window.as_weak();
        let host = Rc::clone(host);
        move |node, property, surface_x, surface_y| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            // Native twin of the raster enum_field branch: query the (pure,
            // read-only) option set and open the dropdown anchored at the button's
            // bottom-left surface point. An empty option set (non-enum or unknown id)
            // never opens, so a stray click is inert. No command, no reprojection --
            // the single committed transaction is the row select that follows.
            let options = host
                .borrow()
                .service()
                .graph_node_property_options(node.as_str(), property.as_str());
            if !options.is_empty() {
                open_graph_enum_popover(
                    &window.global::<EditorBridge>(),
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
/// color channels). Shared by the native property-row commit callback and the
/// raster html-pointer/-key commit branches so every input world hits the identical
/// service setters.
pub(super) fn commit_graph_property_by_component(
    service: &mut EditorService,
    node: &str,
    property: &str,
    component: i32,
    text: &str,
) -> EditorCommandResult {
    if component < 0 {
        service
            .set_graph_node_property_by_text(node, property, text)
            .0
    } else {
        service
            .set_graph_node_property_component_by_text(node, property, component as usize, text)
            .0
    }
}

/// Surface-space anchor for the enum dropdown. Prefers the field's own layout
/// rect (bottom-left, so the popover drops directly beneath the field exactly as
/// the raster draws it); if that rect was unavailable, falls back to the click
/// point converted from normalized to surface space.
fn enum_field_anchor(
    window: &MainWindow,
    field_rect: Option<[f32; 4]>,
    click: [f32; 2],
) -> [f32; 2] {
    match field_rect {
        Some([x, y, _w, h]) => [x, y + h],
        None => {
            let bridge = window.global::<EditorBridge>();
            [
                click[0] * bridge.get_graph_surface_width(),
                click[1] * bridge.get_graph_surface_height(),
            ]
        }
    }
}

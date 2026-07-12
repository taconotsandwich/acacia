//! Stable-id Graph panel actions.
//!
//! The Slint surface owns only gesture preview state. Every committed edit is a
//! single editor-service transaction, which updates `.acaciadata`, journals the
//! exact bytes, and recompiles through the domain importer.

use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use slint::ComponentHandle;

use crate::{EditorBridge, MainWindow};

use super::command_helpers::run_command;
use super::graph_surface::{dispatch_graph_html_key, dispatch_graph_html_pointer};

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
            if let (Some(node), Some(property), Some(value)) = (
                interaction.node_id.as_deref(),
                interaction.property.as_deref(),
                interaction.value.as_deref(),
            ) {
                run_command(&host, &window, |service| {
                    service
                        .set_graph_node_property_by_text(node, property, value)
                        .0
                });
                return;
            }
            if let (Some(role), Some(id)) = (
                interaction.target_role.as_deref(),
                interaction.target_id.as_deref(),
            ) {
                run_command(&host, &window, |service| {
                    service.select_graph_element_by_id(role, id, false)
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
                run_command(&host, &window, |service| {
                    service
                        .set_graph_node_property_by_text(node, property, value)
                        .0
                });
            }
        }
    });
}

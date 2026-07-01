use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use slint::{ComponentHandle, SharedString};

use crate::dock;
use crate::dock::bind::DockState;
use crate::{EditorBridge, MainWindow};

use super::console::push_console_error;
use super::dock_floating::{remove_floating_panel, show_floating_panel};
use super::managed_declarations::is_managed_window_id;
use super::surface_sync::clear_panel_drag;
use super::viewport_surfaces::sync_viewport_context_from_dock;

/// Wire the dock callbacks: tab selection, splitter drag, and the dock-area
/// resize round-trip. Each mutates the dock state, then re-solves and pushes
/// fresh leaf/splitter models. Mirrors `run_command`'s borrow-then-sync shape
/// over the dock cell, which is kept separate from the host cell so the two
/// borrows never nest.
pub(super) fn wire_dock(
    window: &MainWindow,
    dock: &Rc<RefCell<DockState>>,
    host: &Rc<RefCell<EditorHost>>,
    managed_editor: &Rc<crate::managed_editor::ManagedEditorDeclarations>,
    viewport_frame_requests: &Rc<RefCell<u8>>,
) {
    let bridge = window.global::<EditorBridge>();

    bridge.on_dock_area_resized({
        let dock = Rc::clone(dock);
        let weak = window.as_weak();
        move |w, h| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            with_dock(&dock, &window, |state| state.set_area(w, h));
        }
    });

    // Record the dock area's window-relative origin so panel-tab drags (which
    // arrive in window coordinates) can be translated into dock-area space. No
    // re-solve: the origin only shifts the drag coordinate frame.
    bridge.on_dock_area_origin({
        let dock = Rc::clone(dock);
        move |x, y| {
            dock.borrow_mut().set_area_origin(x, y);
        }
    });

    bridge.on_select_tab({
        let dock = Rc::clone(dock);
        let host = Rc::clone(host);
        let viewport_frame_requests = Rc::clone(viewport_frame_requests);
        let weak = window.as_weak();
        move |leaf, tab| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            with_dock_save(&dock, &window, |state| {
                state.select_tab(leaf.max(0) as usize, tab.max(0) as usize)
            });
            sync_viewport_context_from_dock(&window, &dock, &host, &viewport_frame_requests);
        }
    });

    bridge.on_drag_splitter({
        let dock = Rc::clone(dock);
        let weak = window.as_weak();
        move |index, cursor| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            with_dock(&dock, &window, |state| {
                state.drag_splitter(index.max(0) as usize, cursor)
            });
        }
    });

    bridge.on_toggle_panel({
        let dock = Rc::clone(dock);
        let host = Rc::clone(host);
        let managed_editor = Rc::clone(managed_editor);
        let weak = window.as_weak();
        move |panel| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let panel = panel.to_string();
            let was_floating = dock.borrow().is_floating(&panel);
            let was_mounted = dock.borrow().is_panel_mounted(&panel);
            with_dock_save(&dock, &window, |state| state.toggle_panel(&panel));
            let is_floating = dock.borrow().is_floating(&panel);
            let is_mounted = dock.borrow().is_panel_mounted(&panel);
            if was_floating && !is_floating {
                remove_floating_panel(&panel);
            }
            if !was_floating && is_floating {
                show_floating_panel(&window, &dock, &host, panel.as_str());
            }
            if is_managed_window_id(&managed_editor, panel.as_str()) && was_mounted != is_mounted {
                let result = if is_mounted {
                    crate::managed_editor::open_window(panel.as_str())
                } else {
                    crate::managed_editor::close_window(panel.as_str())
                };
                if let Err(err) = result {
                    push_console_error(
                        &window,
                        &host,
                        format!("managed window '{panel}' lifecycle failed: {err}"),
                        "managed editor",
                    );
                }
            }
        }
    });

    bridge.on_reset_layout({
        let dock = Rc::clone(dock);
        let weak = window.as_weak();
        move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            with_dock_save(&dock, &window, |state| state.reset());
        }
    });

    bridge.on_drop_panel({
        let dock = Rc::clone(dock);
        let weak = window.as_weak();
        move |leaf, panel, nx, ny| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            with_dock_save(&dock, &window, |state| {
                state.drop_panel(leaf.max(0) as usize, &panel, nx, ny)
            });
        }
    });

    // --- Panel-tab drag docking ---
    // A tab drag crossed the start threshold: seed the drag globals so the avatar
    // and preview render. No tree mutation yet — the drop decides where it lands.
    bridge.on_panel_drag_started({
        let weak = window.as_weak();
        move |panel| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let drag = window.global::<EditorBridge>();
            drag.set_panel_drag_active(true);
            drag.set_panel_drag_panel_id(panel.clone());
            drag.set_panel_drag_title(SharedString::from(dock::registry::title_for(
                panel.as_str(),
            )));
            drag.set_panel_drag_hovered_leaf(-1);
            drag.set_panel_drag_hovered_zone(-1);
        }
    });

    // The dragged tab moved (window coords): hit-test the leaf under the cursor,
    // classify the drop zone within its body, and write the avatar position, the
    // hovered leaf/zone, and that leaf's window-relative rect back to the bridge so
    // the overlay can draw the preview. Non-mutating.
    bridge.on_panel_drag_moved({
        let dock = Rc::clone(dock);
        let weak = window.as_weak();
        move |x, y| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let bridge = window.global::<EditorBridge>();
            bridge.set_panel_drag_x(x);
            bridge.set_panel_drag_y(y);
            let panel = bridge.get_panel_drag_panel_id().to_string();
            let state = dock.borrow();
            let (ax, ay) = state.window_to_area(x, y);
            match state.leaf_at(ax, ay) {
                Some(leaf) => {
                    let zone = state
                        .hover_zone_for_panel(leaf, panel.as_str(), ax, ay)
                        .map(dock::projection::zone_to_int)
                        .unwrap_or(-1);
                    bridge.set_panel_drag_hovered_leaf(leaf as i32);
                    bridge.set_panel_drag_hovered_zone(zone);
                    if let Some((rx, ry, rw, rh)) = state.leaf_rect(leaf) {
                        // Back to window coords for the overlay (which lives at the
                        // window root, not inside the dock area).
                        let (ox, oy) = state.area_origin();
                        bridge.set_panel_drag_leaf_x(rx + ox);
                        bridge.set_panel_drag_leaf_y(ry + oy);
                        bridge.set_panel_drag_leaf_w(rw);
                        bridge.set_panel_drag_leaf_h(rh);
                    }
                }
                None => {
                    bridge.set_panel_drag_hovered_leaf(-1);
                    bridge.set_panel_drag_hovered_zone(-1);
                }
            }
        }
    });

    // The dragged tab was released (window coords). Over a leaf: dock the panel at
    // the resolved zone (center = add tab, edge = split). Outside every leaf: float
    // it into a native window (the same path the old dock-out button used). Either
    // way: clear the drag state, push fresh models, and persist the layout.
    bridge.on_panel_drag_dropped({
        let dock = Rc::clone(dock);
        let host = Rc::clone(host);
        let weak = window.as_weak();
        move |x, y| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let panel = window
                .global::<EditorBridge>()
                .get_panel_drag_panel_id()
                .to_string();
            // Resolve the target from the cursor (dock-area coords).
            let target = {
                let state = dock.borrow();
                let (ax, ay) = state.window_to_area(x, y);
                state.leaf_at(ax, ay).and_then(|leaf| {
                    state
                        .hover_zone_for_panel(leaf, panel.as_str(), ax, ay)
                        .map(|zone| (leaf, zone))
                })
            };
            clear_panel_drag(&window);
            if panel.is_empty() {
                return;
            }
            match target {
                Some((leaf, zone)) => {
                    with_dock_save(&dock, &window, |state| {
                        state.drop_panel_zone(leaf, panel.as_str(), zone)
                    });
                }
                None => {
                    let did_float = with_dock_save_result(&dock, &window, |state| {
                        state.float_panel(panel.as_str())
                    });
                    if did_float {
                        show_floating_panel(&window, &dock, &host, panel.as_str());
                    }
                }
            }
        }
    });

    bridge.on_dock_floating_panel({
        let dock = Rc::clone(dock);
        let weak = window.as_weak();
        move |panel| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let panel = panel.to_string();
            let docked = with_dock_save_result(&dock, &window, |state| {
                state.dock_floating_panel(panel.as_str())
            });
            if docked {
                remove_floating_panel(panel.as_str());
            }
        }
    });

    // Persist the layout at the end of a splitter drag (the live `moved` events
    // update weights without thrashing the disk).
    bridge.on_save_layout({
        let dock = Rc::clone(dock);
        move || {
            dock.borrow().save();
        }
    });
}

/// Mutate the dock state, then re-solve and push fresh models — all in one
/// borrow of the dock cell. The window borrow is independent.
fn with_dock(dock: &Rc<RefCell<DockState>>, window: &MainWindow, f: impl FnOnce(&mut DockState)) {
    let mut state = dock.borrow_mut();
    f(&mut state);
    state.push_models(window);
}

/// Like [`with_dock`], but also persists the layout — used for structural
/// changes (tab select, open/close, reset) that alter the saved spec. Resize and
/// live splitter drags use [`with_dock`] and persist separately.
pub(super) fn with_dock_save(
    dock: &Rc<RefCell<DockState>>,
    window: &MainWindow,
    f: impl FnOnce(&mut DockState),
) {
    with_dock_save_result(dock, window, |state| {
        f(state);
    });
}

fn with_dock_save_result<T>(
    dock: &Rc<RefCell<DockState>>,
    window: &MainWindow,
    f: impl FnOnce(&mut DockState) -> T,
) -> T {
    let mut state = dock.borrow_mut();
    let result = f(&mut state);
    state.push_models(window);
    state.save();
    result
}

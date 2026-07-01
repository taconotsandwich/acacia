use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use acacia_editor::host::EditorHost;
use slint::{CloseRequestResponse, ComponentHandle, LogicalPosition, LogicalSize, SharedString};

use crate::dock;
use crate::dock::bind::DockState;
use crate::{EditorBridge, FloatingPanelWindow, MainWindow};

use super::console::push_console_error;
use super::floating_forwarders::wire_floating_action_forwarders;
use super::inspector_helpers::layer_mask_bit_set;
use super::managed_declarations::is_managed_window_id;
use super::surface_sync::{
    bind_menu_models, clear_panel_drag, copy_bridge_view_state, sync_all_surfaces_to_floating,
};
use super::viewport_surfaces::sync_viewport_context_from_dock;

thread_local! {
    static FLOATING_WINDOWS: RefCell<Vec<FloatingPanelWindow>> = RefCell::new(Vec::new());
}

pub(super) fn for_each_floating_window(mut f: impl FnMut(&FloatingPanelWindow)) {
    FLOATING_WINDOWS.with(|cell| {
        for floating in cell.borrow().iter() {
            f(floating);
        }
    });
}

pub(super) fn find_floating_window_map<T>(
    mut f: impl FnMut(&FloatingPanelWindow) -> Option<T>,
) -> Option<T> {
    FLOATING_WINDOWS.with(|cell| cell.borrow().iter().find_map(|floating| f(floating)))
}

/// Recreate the floating OS windows for every panel the saved layout restored as
/// floating. Each goes through the same wiring runtime floating uses, so a
/// restored float has live menus, tooltips, and panel content — never a
/// windowless ghost.
pub(super) fn restore_floating_panels(
    window: &MainWindow,
    dock: &Rc<RefCell<DockState>>,
    host: &Rc<RefCell<EditorHost>>,
) {
    let panels = dock.borrow().floating_panels();
    for panel in panels {
        restore_floating_panel(window, dock, host, &panel);
    }
}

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

fn show_floating_panel(
    window: &MainWindow,
    dock: &Rc<RefCell<DockState>>,
    host: &Rc<RefCell<EditorHost>>,
    panel: &str,
) {
    show_floating_panel_inner(window, dock, host, panel, true);
}

/// Recreate the floating window for a panel restored as floating from the saved
/// layout, using the exact same wiring runtime floating uses. Ordering differs:
/// a restored float must NOT make itself key (that would steal focus from the
/// just-shown main window), so it `show()`s without `order_window_front`.
fn restore_floating_panel(
    window: &MainWindow,
    dock: &Rc<RefCell<DockState>>,
    host: &Rc<RefCell<EditorHost>>,
    panel: &str,
) {
    show_floating_panel_inner(window, dock, host, panel, false);
}

fn show_floating_panel_inner(
    window: &MainWindow,
    dock: &Rc<RefCell<DockState>>,
    host: &Rc<RefCell<EditorHost>>,
    panel: &str,
    bring_to_front: bool,
) {
    if floating_panel_exists(panel) {
        return;
    }
    let floating = match FloatingPanelWindow::new() {
        Ok(window) => window,
        Err(err) => {
            push_console_error(
                window,
                host,
                format!("failed to create floating panel {panel}: {err}"),
                "dock",
            );
            with_dock_save(dock, window, |state| {
                state.dock_floating_panel(panel);
            });
            return;
        }
    };
    floating.set_panel_id(SharedString::from(panel));
    let panel_title = dock.borrow().title_for(panel);
    floating.set_panel_title(SharedString::from(panel_title.as_str()));
    floating.window().set_size(LogicalSize::new(520.0, 620.0));
    let main_pos = window.window().position();
    let scale = window.window().scale_factor();
    let logical = LogicalPosition::from_physical(main_pos, scale);
    floating
        .window()
        .set_position(LogicalPosition::new(logical.x + 72.0, logical.y + 72.0));

    wire_floating_action_forwarders(&floating, window);
    // focus-window-root is per-window-local (NOT forwarded): a floating window's
    // popup search field must re-arm THIS floating window's root scope, not the
    // main window's, so a popup closed by any path restores focus here.
    floating.global::<EditorBridge>().on_focus_window_root({
        let weak = floating.as_weak();
        move || {
            if let Some(floating) = weak.upgrade() {
                floating.invoke_give_root_focus();
            }
        }
    });
    // layer-mask-bit-set is a pure query the checklist popup runs per row; like
    // focus-window-root it is window-local (a forwarded callback cannot return a
    // value), so each floating window gets its own copy of the `u32` decoder.
    floating
        .global::<EditorBridge>()
        .on_layer_mask_bit_set(|raw_mask, bit| layer_mask_bit_set(raw_mask.as_str(), bit));
    {
        let source = window.global::<EditorBridge>();
        let target = floating.global::<EditorBridge>();
        copy_bridge_view_state(&source, &target);
        bind_menu_models(&source, &target);
    }
    let snapshot = host.borrow().service().snapshot();
    sync_all_surfaces_to_floating(window, &floating, &snapshot);

    floating.window().on_close_requested({
        let weak = window.as_weak();
        let panel = panel.to_string();
        move || {
            if let Some(window) = weak.upgrade() {
                window
                    .global::<EditorBridge>()
                    .invoke_dock_floating_panel(SharedString::from(panel.as_str()));
            }
            CloseRequestResponse::HideWindow
        }
    });

    if let Err(err) = floating.show() {
        push_console_error(
            window,
            host,
            format!("failed to show floating panel {panel}: {err}"),
            "dock",
        );
        with_dock_save(dock, window, |state| {
            state.dock_floating_panel(panel);
        });
        return;
    }
    // `show()` alone does not guarantee front ordering: when the float is
    // created inside a drag-release handler, AppKit finishes processing the
    // release in the (key) main window, which re-raises it over the brand-new
    // float — live symptom: a tab dragged outside the dock "floated" invisibly
    // behind the maximized main window. On the startup restore path we skip this:
    // the float should appear without grabbing key from the just-shown main
    // window.
    if bring_to_front {
        order_window_front(floating.window());
    }
    FLOATING_WINDOWS.with(|cell| cell.borrow_mut().push(floating));
}

/// Order a just-shown window above its siblings and make it key. See the call
/// site in [`show_floating_panel`] for why `show()` alone is not enough.
#[cfg(target_os = "macos")]
fn order_window_front(window: &slint::Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let provider = window.window_handle();
    let Ok(handle) = provider.window_handle() else {
        return;
    };
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return;
    };
    // SAFETY: as in `set_main_window_document_edited` — the pointer is a live
    // NSView owned by the Slint winit backend for the duration of this call
    // (we are on the UI thread, mid event-loop).
    let ns_view: &objc2_app_kit::NSView =
        unsafe { appkit.ns_view.cast::<objc2_app_kit::NSView>().as_ref() };
    if let Some(ns_window) = ns_view.window() {
        ns_window.makeKeyAndOrderFront(None);
    }
}

#[cfg(not(target_os = "macos"))]
fn order_window_front(_window: &slint::Window) {}

fn floating_panel_exists(panel: &str) -> bool {
    FLOATING_WINDOWS.with(|cell| {
        cell.borrow()
            .iter()
            .any(|floating| floating.get_panel_id().as_str() == panel)
    })
}

fn remove_floating_panel(panel: &str) {
    FLOATING_WINDOWS.with(|cell| {
        let mut windows = cell.borrow_mut();
        let mut removed = Vec::new();
        let mut index = 0;
        while index < windows.len() {
            if windows[index].get_panel_id().as_str() == panel {
                let _ = windows[index].hide();
                removed.push(windows.remove(index));
            } else {
                index += 1;
            }
        }
        // The dock-back button (and the floating menu bar's panel toggle) reach
        // here from INSIDE the floating window's own input dispatch. Dropping
        // the component instance there leaves Slint's process_mouse_input with
        // a dead weak — WindowInner::component() unwraps None and the panic
        // aborts across the AppKit frame. Hide now, drop one event-loop pass
        // later, after the dispatch that delivered the click has unwound.
        if !removed.is_empty() {
            slint::Timer::single_shot(Duration::ZERO, move || drop(removed));
        }
    });
}

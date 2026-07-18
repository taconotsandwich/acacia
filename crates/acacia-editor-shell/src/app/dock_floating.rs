use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use acacia_editor::host::EditorHost;
use slint::{CloseRequestResponse, ComponentHandle, LogicalPosition, LogicalSize, SharedString};

use crate::dock::bind::DockState;
use crate::{EditorBridge, FloatingPanelWindow, MainWindow};

use super::asset_actions::{asset_drag_id, asset_drag_payload};
use super::console::push_console_error;
use super::dock_actions::with_dock_save;
use super::floating_forwarders::wire_floating_action_forwarders;
use super::inspector_helpers::layer_mask_bit_set;
use super::surface_sync::{
    bind_menu_models, copy_bridge_view_state, sync_all_surfaces_to_floating,
};
use super::wheel_scroll::install_wheel_scroll_hook;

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

pub(super) fn restore_floating_panels(
    window: &MainWindow,
    dock: &Rc<RefCell<DockState>>,
    host: &Rc<RefCell<EditorHost>>,
) {
    // Recreate restored floating windows through the same wiring as runtime
    // floating, so restored panels get live menus, callbacks, and content.
    let panels = dock.borrow().floating_panels();
    for panel in panels {
        restore_floating_panel(window, dock, host, &panel);
    }
}

pub(super) fn show_floating_panel(
    window: &MainWindow,
    dock: &Rc<RefCell<DockState>>,
    host: &Rc<RefCell<EditorHost>>,
    panel: &str,
) {
    show_floating_panel_inner(window, dock, host, panel, true);
}

fn restore_floating_panel(
    window: &MainWindow,
    dock: &Rc<RefCell<DockState>>,
    host: &Rc<RefCell<EditorHost>>,
    panel: &str,
) {
    // Startup restore should not steal key focus from the just-shown main
    // window, so restored floats skip the explicit front-ordering path.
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
    install_wheel_scroll_hook(floating.window());
    floating.set_panel_id(SharedString::from(panel));
    let panel_title = dock.borrow().title_for(panel);
    floating.set_panel_title(SharedString::from(panel_title.as_str()));
    // The duplicated MenuBar (region.slint's FloatingPanelWindow) only earns its
    // keep on macOS, where the menu bar is per-key-window; every other platform
    // already shares MAIN's single native menu bar (finding E26).
    floating
        .global::<EditorBridge>()
        .set_floating_menu_bar_enabled(cfg!(target_os = "macos"));
    floating.window().set_size(LogicalSize::new(520.0, 620.0));
    let main_pos = window.window().position();
    let scale = window.window().scale_factor();
    let logical = LogicalPosition::from_physical(main_pos, scale);
    floating
        .window()
        .set_position(LogicalPosition::new(logical.x + 72.0, logical.y + 72.0));

    wire_floating_action_forwarders(&floating, window);
    floating
        .global::<crate::EditorActions>()
        .on_focus_window_root({
            let weak = floating.as_weak();
            move || {
                if let Some(floating) = weak.upgrade() {
                    floating.invoke_give_root_focus();
                }
            }
        });
    floating
        .global::<crate::EditorActions>()
        .on_layer_mask_bit_set(|raw_mask, bit| layer_mask_bit_set(raw_mask.as_str(), bit));
    // Stateless asset drag-payload helpers, wired per window like
    // layer-mask-bit-set: a floating Assets panel builds payloads and floating
    // hierarchy/inspector drop targets read them via their own bridge instance.
    floating
        .global::<crate::EditorActions>()
        .on_asset_drag_payload(|asset_id| asset_drag_payload(asset_id.as_str()));
    floating
        .global::<crate::EditorActions>()
        .on_asset_drag_id(|data| asset_drag_id(&data));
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
                    .global::<crate::EditorActions>()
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
    // `show()` alone does not guarantee front ordering after a drag-release
    // handler; AppKit can re-raise the key main window over the new float.
    if bring_to_front {
        order_window_front(floating.window());
    }
    FLOATING_WINDOWS.with(|cell| cell.borrow_mut().push(floating));
}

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
    // SAFETY: the pointer is a live NSView owned by Slint's winit backend for
    // the duration of this UI-thread event-loop call.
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

pub(super) fn remove_floating_panel(panel: &str) {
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
        // Dock-back can be invoked from inside the floating window's input
        // dispatch; defer dropping the component until that dispatch unwinds.
        if !removed.is_empty() {
            slint::Timer::single_shot(Duration::ZERO, move || drop(removed));
        }
    });
}

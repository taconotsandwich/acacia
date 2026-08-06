use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::session::EditorSession;
use slint::{CloseRequestResponse, ComponentHandle, LogicalPosition, LogicalSize, SharedString};

use crate::dock::bind::DockState;
use crate::dock::registry;
use crate::thumbnails::ThumbnailCache;
use crate::{EditorBridge, FloatingPanelWindow, MainWindow};

use super::asset_actions::{asset_drag_id, asset_drag_payload};
use super::controls_logic::wire_controls_logic;
use super::floating_forwarders::wire_floating_action_forwarders;
use super::floating_windows::FloatingWindows;
use super::inspector_helpers::layer_mask_bit_set;
use super::surface_projection::{
    bind_menu_models, copy_bridge_view_state, sync_all_surfaces_to_floating,
};
use super::wheel_scroll::install_wheel_scroll_hook;

impl FloatingWindows {
    pub(super) fn restore_panels(
        &self,
        window: &MainWindow,
        dock: &Rc<RefCell<DockState>>,
        session: &Rc<RefCell<EditorSession>>,
        thumbnails: &ThumbnailCache,
    ) -> Vec<(String, String)> {
        // Recreate restored floating windows through the same wiring as runtime
        // floating, so restored panels get live menus, callbacks, and content.
        let panels = dock.borrow().floating_panels();
        panels
            .into_iter()
            .filter_map(|panel| {
                self.restore_panel(window, dock, session, thumbnails, &panel)
                    .err()
                    .map(|error| (panel, error))
            })
            .collect()
    }

    pub(super) fn show_panel(
        &self,
        window: &MainWindow,
        dock: &Rc<RefCell<DockState>>,
        session: &Rc<RefCell<EditorSession>>,
        thumbnails: &ThumbnailCache,
        panel: &str,
    ) -> Result<(), String> {
        self.show_panel_inner(window, dock, session, thumbnails, panel, true)
    }

    fn restore_panel(
        &self,
        window: &MainWindow,
        dock: &Rc<RefCell<DockState>>,
        session: &Rc<RefCell<EditorSession>>,
        thumbnails: &ThumbnailCache,
        panel: &str,
    ) -> Result<(), String> {
        // Startup restore should not steal key focus from the just-shown main
        // window, so restored floats skip the explicit front-ordering path.
        self.show_panel_inner(window, dock, session, thumbnails, panel, false)
    }

    fn show_panel_inner(
        &self,
        window: &MainWindow,
        dock: &Rc<RefCell<DockState>>,
        session: &Rc<RefCell<EditorSession>>,
        thumbnails: &ThumbnailCache,
        panel: &str,
        bring_to_front: bool,
    ) -> Result<(), String> {
        if self.contains(panel) {
            return Ok(());
        }
        let floating = match FloatingPanelWindow::new() {
            Ok(window) => window,
            Err(err) => {
                return Err(format!("failed to create floating panel {panel}: {err}"));
            }
        };
        install_wheel_scroll_hook(floating.window());
        floating.set_panel_id(SharedString::from(panel));
        floating.set_panel_known(registry::is_registered_panel(panel));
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
        // Shared widget math is a per-window global too: an unwired floating
        // ControlLogic would silently answer 0.0 for every slider/scrub query.
        wire_controls_logic(&floating);
        {
            let source = window.global::<EditorBridge>();
            let target = floating.global::<EditorBridge>();
            copy_bridge_view_state(&source, &target);
            bind_menu_models(&source, &target);
        }
        let snapshot = session.borrow().snapshot();
        sync_all_surfaces_to_floating(window, &floating, &snapshot, thumbnails);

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
            return Err(format!("failed to show floating panel {panel}: {err}"));
        }
        // `show()` alone does not guarantee front ordering after a drag-release
        // handler; AppKit can re-raise the key main window over the new float.
        if bring_to_front {
            order_window_front(floating.window());
        }
        self.retain_window(floating);
        Ok(())
    }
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

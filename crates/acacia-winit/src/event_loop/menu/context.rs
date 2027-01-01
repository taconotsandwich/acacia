#[cfg(target_os = "macos")]
use std::collections::HashMap;
#[cfg(target_os = "macos")]
use std::sync::Arc;

#[cfg(target_os = "macos")]
use acacia_core::WindowId as AcaciaWindowId;
#[cfg(target_os = "macos")]
use acacia_input_core::PointerId;
#[cfg(target_os = "macos")]
use acacia_window::{PointerKind, WindowEventKind, WindowInputFrames, WindowMenus};

use super::super::AcaciaApp;
#[cfg(target_os = "macos")]
use super::super::AcaciaEvent;

impl AcaciaApp {
    #[cfg(target_os = "macos")]
    pub(in super::super) fn sync_native_contexts(&mut self) {
        let requests = self
            .app
            .world
            .get_resource_mut::<WindowMenus>()
            .map(|mut menus| menus.take_context_requests())
            .unwrap_or_default();
        for request in requests {
            let result = self.show_native_context(&request);
            if let Err(error) = result
                && let Some(mut menus) = self.app.world.get_resource_mut::<WindowMenus>()
            {
                menus.finish_context(request.window, request.id, Err(error));
            }
            // MenuEvent is queued synchronously by AppKit's selection
            // callback. Queue dismissal after it so the selection wins.
            let _ = self
                .event_proxy()
                .send_event(AcaciaEvent::ContextMenuClosed(request.window, request.id));
        }
    }

    #[cfg(target_os = "macos")]
    fn show_native_context(
        &mut self,
        request: &acacia_window::WindowContextMenuRequest,
    ) -> Result<(), acacia_window::WindowContextMenuError> {
        use acacia_window::WindowContextMenuError;
        use muda::ContextMenu;
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let window = self
            .windows
            .get(&request.window)
            .ok_or(WindowContextMenuError::WindowClosed)?
            .clone();
        let handle = window
            .window_handle()
            .map_err(|error| WindowContextMenuError::WindowHandle(Arc::new(error)))?;
        let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
            return Err(WindowContextMenuError::UnsupportedPlatformWindow);
        };
        let mut actions = HashMap::new();
        let menu = super::macos::submenu(&request.menu, request.window, request.text_focused, &mut actions)
            .map_err(|error| WindowContextMenuError::MenuBuild(Arc::new(error)))?;
        self.native_menu.context_actions.extend(
            actions
                .into_iter()
                .map(|(id, (window, command))| (id, (window, request.id, command))),
        );
        let view_height = window.inner_size().to_logical::<f64>(window.scale_factor()).height;
        let [x, y] = appkit_context_menu_position(request.position, view_height);
        let position = muda::dpi::LogicalPosition::new(x, y);
        // SAFETY: `handle.ns_view` is this winit window's live NSView, and the
        // Arc keeps the window and its view alive throughout AppKit's
        // synchronous menu tracking loop on the event-loop thread.
        unsafe {
            menu.show_context_menu_for_nsview(handle.ns_view.as_ptr(), Some(position.into()));
        }
        Ok(())
    }

    #[cfg(target_os = "macos")]
    pub(in super::super) fn close_native_context(
        &mut self,
        window: AcaciaWindowId,
        request: acacia_window::WindowContextMenuId,
    ) {
        self.native_menu.context_actions.retain(|_, (_, id, _)| *id != request);
        if let Some(mut menus) = self.app.world.get_resource_mut::<WindowMenus>() {
            menus.finish_context(window, request, Ok(None));
        }
        if self.windows.contains_key(&window) {
            // AppKit consumes the release that dismisses a menu. Do not leave
            // its opening mouse button held in the application's input frame.
            let buttons = self
                .app
                .world
                .get_resource::<WindowInputFrames>()
                .and_then(|inputs| inputs.get(window).map(|input| input.buttons()))
                .unwrap_or(acacia_window::PointerButtons::EMPTY);
            for button in buttons.iter() {
                self.push_window_event(
                    window,
                    WindowEventKind::PointerButton {
                        pointer: PointerId::MOUSE,
                        kind: PointerKind::Mouse,
                        button,
                        pressed: false,
                    },
                );
            }
        }
        self.request_event_update();
    }
}

/// The point to hand muda for a context menu opening at `position`, logical
/// pixels down from the top-left of a view `view_height` logical pixels tall.
///
/// muda flips the point by the view's height, which places it right in an
/// unflipped NSView, measured up from the bottom. winit's view is flipped and
/// measured down from the top, so the point is flipped here first, as Slint's
/// winit backend does.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn appkit_context_menu_position(position: [f64; 2], view_height: f64) -> [f64; 2] {
    [position[0], view_height - position[1]]
}

#[cfg(test)]
#[path = "../../tests/event_loop/menu/context/mod.rs"]
mod tests;

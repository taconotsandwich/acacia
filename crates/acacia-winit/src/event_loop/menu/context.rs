use super::*;

impl AcaciaApp {
    pub(in super::super) fn sync_native_contexts(&mut self) {
        #[cfg(target_os = "macos")]
        {
            let requests = self
                .app
                .world
                .get_resource_mut::<WindowMenus>()
                .map(|menus| menus.take_context_requests())
                .unwrap_or_default();
            for request in requests {
                let result = self.show_native_context(&request);
                if let Err(error) = result {
                    if let Some(menus) = self.app.world.get_resource_mut::<WindowMenus>() {
                        menus.finish_context(request.window, request.id, Err(error));
                    }
                }
                // MenuEvent is queued synchronously by AppKit's selection
                // callback. Queue dismissal after it so the selection wins.
                let _ = self
                    .event_proxy
                    .send_event(AcaciaEvent::ContextMenuClosed(request.window, request.id));
            }
        }
    }

    #[cfg(target_os = "macos")]
    fn show_native_context(
        &mut self,
        request: &acacia_window::WindowContextMenuRequest,
    ) -> Result<(), String> {
        use muda::ContextMenu;
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let window = self
            .windows
            .get(&request.window)
            .ok_or("The context menu's window closed.")?
            .clone();
        let handle = window.window_handle().map_err(|error| error.to_string())?;
        let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
            return Err("The context menu requires an AppKit window.".into());
        };
        let mut actions = HashMap::new();
        let menu = super::macos::submenu(
            &request.menu,
            request.window,
            request.text_focused,
            &mut actions,
        )
        .map_err(|error| error.to_string())?;
        self.native_menu.context_actions.extend(
            actions
                .into_iter()
                .map(|(id, (window, command))| (id, (window, request.id, command))),
        );
        let position = muda::dpi::LogicalPosition::new(request.position[0], request.position[1]);
        // The Arc keeps this winit window and its NSView alive throughout
        // AppKit's synchronous menu tracking loop on the event-loop thread.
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
        self.native_menu
            .context_actions
            .retain(|_, (_, id, _)| *id != request);
        if let Some(menus) = self.app.world.get_resource_mut::<WindowMenus>() {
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
                .unwrap_or(acacia_window::WindowMouseButtons::EMPTY);
            for button in buttons.iter() {
                self.push_window_event(
                    window,
                    WindowEventKind::PointerButton {
                        pointer: WindowPointerId::MOUSE,
                        kind: WindowPointerKind::Mouse,
                        button,
                        pressed: false,
                    },
                );
            }
        }
        self.request_frame();
    }
}

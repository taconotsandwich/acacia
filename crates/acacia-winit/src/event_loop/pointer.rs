fn native_cursor_grab(mode: CursorLockMode) -> CursorGrabMode {
    match mode {
        CursorLockMode::None => CursorGrabMode::None,
        CursorLockMode::Locked => CursorGrabMode::Locked,
        CursorLockMode::Confined => CursorGrabMode::Confined,
    }
}

fn initialize_pointer(window: &Window, descriptor: &WindowDescriptor) -> Result<(), String> {
    let capabilities = crate::pointer::capabilities();
    if !descriptor.cursor_visible {
        crate::pointer::apply(capabilities, PointerOperation::Visibility(false), || {
            window.set_cursor_visible(false);
            Ok(())
        })?;
    }
    if descriptor.click_through {
        crate::pointer::apply(capabilities, PointerOperation::ClickThrough(true), || {
            window.set_cursor_hittest(false)
        })?;
    }
    if descriptor.cursor_grab != CursorLockMode::None {
        crate::pointer::apply(
            capabilities,
            acacia_window::pointer_grab(descriptor.cursor_grab),
            || window.set_cursor_grab(native_cursor_grab(descriptor.cursor_grab)),
        )?;
    }
    Ok(())
}

impl AcaciaApp {
    fn apply_pointer_command(&mut self, id: AcaciaWindowId, command: &WindowCommand) {
        let Some(window) = self.windows.get(&id) else {
            return;
        };
        let Some(operation) = command.pointer_operation() else {
            return;
        };
        let reveal = self
            .app
            .world
            .get_resource::<Windows>()
            .and_then(|windows| {
                windows
                    .get(id)
                    .map(|state| state.cursor_icon == WindowCursorIcon::Hidden)
            })
            .unwrap_or(false);
        let result = crate::pointer::apply(crate::pointer::capabilities(), operation, || {
            match command {
                WindowCommand::SetCursorVisible { visible, .. } => {
                    window.set_cursor_visible(*visible)
                }
                WindowCommand::SetCursorGrab { mode, .. } => {
                    window.set_cursor_grab(native_cursor_grab(*mode))?
                }
                WindowCommand::SetCursorIcon { icon, .. } => {
                    if *icon == WindowCursorIcon::Hidden {
                        window.set_cursor_visible(false);
                    } else {
                        if reveal {
                            window.set_cursor_visible(true);
                        }
                        window.set_cursor(winit_cursor_icon(*icon));
                    }
                }
                _ => unreachable!("non-pointer command"),
            }
            Ok(())
        });
        if let Err(error) = result {
            tracing::error!(window = id.0, ?operation, %error, "pointer command failed");
            return;
        }
        self.update_window_state(id, |state| state.record_pointer_command(command));
    }

    fn apply_cursor_state(&mut self) {
        if !self.windows.contains_key(&PRIMARY_WINDOW_ID) {
            return;
        }
        let Some(commands) =
            acacia_window::take_input_cursor_request(&mut self.app.world, PRIMARY_WINDOW_ID)
        else {
            return;
        };
        for command in &commands {
            self.apply_pointer_command(PRIMARY_WINDOW_ID, command);
        }
        acacia_window::report_input_cursor(&mut self.app.world);
    }
}

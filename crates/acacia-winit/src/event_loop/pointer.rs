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
        self.update_window_state(id, |state| record_pointer_command(state, command));
    }

    fn apply_cursor_state(&mut self) {
        if !self.windows.contains_key(&PRIMARY_WINDOW_ID) {
            return;
        }
        let (lock_mode, visible) = {
            let Some(cursor) = self.app.world.get_resource_mut::<CursorState>() else {
                return;
            };
            if !cursor.dirty {
                return;
            }
            cursor.dirty = false;
            (cursor.lock_mode, cursor.visible)
        };
        let mode = match lock_mode {
            InputCursorLockMode::None => CursorLockMode::None,
            InputCursorLockMode::Locked => CursorLockMode::Locked,
            InputCursorLockMode::Confined => CursorLockMode::Confined,
        };
        self.apply_pointer_command(
            PRIMARY_WINDOW_ID,
            &WindowCommand::SetCursorGrab {
                id: PRIMARY_WINDOW_ID,
                mode,
            },
        );
        self.apply_pointer_command(
            PRIMARY_WINDOW_ID,
            &WindowCommand::SetCursorVisible {
                id: PRIMARY_WINDOW_ID,
                visible,
            },
        );
        // A rejected request must not persist as if it were applied. The next
        // input request starts from the last successful native state.
        if let Some((visible, grab)) = self
            .app
            .world
            .get_resource::<WindowState>()
            .map(|state| (state.cursor_visible, state.cursor_grab))
        {
            let cursor = self.app.world.resource_mut::<CursorState>();
            cursor.visible = visible;
            cursor.lock_mode = match grab {
                CursorLockMode::None => InputCursorLockMode::None,
                CursorLockMode::Locked => InputCursorLockMode::Locked,
                CursorLockMode::Confined => InputCursorLockMode::Confined,
            };
        }
    }
}

fn record_pointer_command(state: &mut WindowState, command: &WindowCommand) {
    match command {
        WindowCommand::SetCursorVisible { visible, .. } => state.cursor_visible = *visible,
        WindowCommand::SetCursorGrab { mode, .. } => state.cursor_grab = *mode,
        WindowCommand::SetCursorIcon { icon, .. } => {
            if *icon == WindowCursorIcon::Hidden {
                state.cursor_visible = false;
            } else if state.cursor_icon == WindowCursorIcon::Hidden {
                state.cursor_visible = true;
            }
            state.cursor_icon = *icon;
        }
        _ => unreachable!("non-pointer command"),
    }
}

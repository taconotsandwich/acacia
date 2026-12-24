use acacia_core::CursorLockMode;
use acacia_input_core::pointer::PointerOperation;
use acacia_window::{
    CursorIcon as AcaciaCursorIcon, PRIMARY_WINDOW_ID, WindowCommand, WindowDescriptor, WindowId as AcaciaWindowId,
    Windows,
};
use winit::event_loop::ActiveEventLoop;
use winit::window::{CursorGrabMode, Window};

use super::AcaciaApp;
use super::frame::winit_cursor_icon;

fn native_cursor_grab(mode: CursorLockMode) -> CursorGrabMode {
    match mode {
        CursorLockMode::None => CursorGrabMode::None,
        CursorLockMode::Locked => CursorGrabMode::Locked,
        CursorLockMode::Confined => CursorGrabMode::Confined,
    }
}

pub(super) fn initialize_pointer(window: &Window, descriptor: &WindowDescriptor) -> Result<CursorLockMode, String> {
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
    let applied = if descriptor.cursor_grab == CursorLockMode::None {
        CursorLockMode::None
    } else {
        crate::pointer::apply_grab(capabilities, descriptor.cursor_grab, |mode| {
            window.set_cursor_grab(native_cursor_grab(mode))
        })
    };
    if descriptor.cursor_grab == CursorLockMode::Locked && applied == CursorLockMode::Confined {
        window.set_cursor_visible(false);
    }
    Ok(applied)
}

impl AcaciaApp {
    pub(super) fn apply_pointer_command(
        &mut self,
        event_loop: &ActiveEventLoop,
        id: AcaciaWindowId,
        command: &WindowCommand,
    ) {
        let Some(window) = self.windows.get(&id) else {
            return;
        };
        let Some(operation) = command.pointer_operation() else {
            return;
        };
        if let WindowCommand::SetCursorGrab { mode, .. } = command {
            let applied = crate::pointer::apply_grab(crate::pointer::capabilities(), *mode, |mode| {
                window.set_cursor_grab(native_cursor_grab(mode))
            });
            let hidden = *mode == CursorLockMode::Locked && applied == CursorLockMode::Confined;
            if hidden {
                window.set_cursor_visible(false);
            }
            self.update_window_state(id, |state| {
                state.cursor_grab = applied;
                if hidden {
                    state.cursor_visible = false;
                }
            });
            return;
        }
        let reveal = self
            .app
            .world
            .get_resource::<Windows>()
            .and_then(|windows| {
                windows
                    .get(id)
                    .map(|state| state.cursor_icon == AcaciaCursorIcon::Hidden)
            })
            .unwrap_or(false);
        let picture = match command {
            WindowCommand::SetCursorImage { image, .. } => match crate::pointer::cursor_source(image) {
                Ok(source) => Some(source),
                Err(error) => {
                    tracing::error!(window = id.0, ?operation, %error, "pointer command failed");
                    return;
                }
            },
            _ => None,
        };
        let result = crate::pointer::apply(crate::pointer::capabilities(), operation, || {
            match command {
                WindowCommand::SetCursorVisible { visible, .. } => {
                    window.set_cursor_visible(*visible);
                    if *visible && reveal {
                        window.set_cursor(winit_cursor_icon(AcaciaCursorIcon::Default));
                    }
                }
                WindowCommand::SetCursorIcon { icon, .. } => {
                    if *icon == AcaciaCursorIcon::Hidden {
                        window.set_cursor_visible(false);
                    } else {
                        if reveal {
                            window.set_cursor_visible(true);
                        }
                        window.set_cursor(winit_cursor_icon(*icon));
                    }
                }
                WindowCommand::SetCursorImage { .. } => {
                    if reveal {
                        window.set_cursor_visible(true);
                    }
                    if let Some(source) = picture {
                        window.set_cursor(event_loop.create_custom_cursor(source));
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

    pub(super) fn apply_cursor_state(&mut self, event_loop: &ActiveEventLoop) {
        if self.windows.contains_key(&PRIMARY_WINDOW_ID)
            && let Some(commands) = acacia_window::take_input_cursor_request(&mut self.app.world, PRIMARY_WINDOW_ID)
        {
            for command in &commands {
                self.apply_pointer_command(event_loop, PRIMARY_WINDOW_ID, command);
            }
        }
        let ids: Vec<_> = self.windows.keys().copied().collect();
        for id in ids {
            for command in acacia_window::take_input_cursor_appearance_commands(&mut self.app.world, id) {
                self.apply_pointer_command(event_loop, id, &command);
            }
        }
        acacia_window::report_input_cursor(&mut self.app.world);
    }
}

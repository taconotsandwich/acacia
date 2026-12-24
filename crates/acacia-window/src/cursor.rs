//! The shapes a window's pointer takes.

use acacia_ecs::World;
pub use acacia_input_core::cursor::{CursorIcon, CursorState, WindowCursorImage};
pub use acacia_input_core::pointer::{PointerCapabilities, PointerOperation, UnsupportedPointerOperation};

impl crate::WindowDescriptor {
    pub(crate) fn validate_pointer(
        &self,
        capabilities: PointerCapabilities,
    ) -> Result<(), UnsupportedPointerOperation> {
        capabilities.action(PointerOperation::Visibility(self.cursor_visible))?;
        capabilities.action(PointerOperation::ClickThrough(self.click_through))?;
        Ok(())
    }
}

impl crate::WindowState {
    /// Record a pointer command the window applied. A command that is not
    /// about the pointer changes nothing.
    pub fn record_pointer_command(&mut self, command: &crate::WindowCommand) {
        use crate::WindowCommand;
        match command {
            WindowCommand::SetCursorVisible { visible, .. } => self.cursor_visible = *visible,
            WindowCommand::SetCursorGrab { mode, .. } => self.cursor_grab = *mode,
            WindowCommand::SetCursorIcon { icon, .. } => {
                if *icon == CursorIcon::Hidden {
                    self.cursor_visible = false;
                } else if self.cursor_icon == CursorIcon::Hidden {
                    self.cursor_visible = true;
                }
                self.cursor_icon = *icon;
                self.cursor_image = None;
            }
            WindowCommand::SetCursorImage { image, .. } => {
                if self.cursor_icon == CursorIcon::Hidden {
                    self.cursor_visible = true;
                }
                self.cursor_icon = CursorIcon::Default;
                self.cursor_image = Some(image.clone());
            }
            _ => {}
        }
    }
}

/// Take the cursor the input API asked for since a window last applied one,
/// as the commands that apply it to window `id`.
pub fn take_input_cursor_request(world: &mut World, id: crate::WindowId) -> Option<[crate::WindowCommand; 2]> {
    let mut cursor = world.get_resource_mut::<CursorState>().filter(|cursor| cursor.dirty)?;
    cursor.dirty = false;
    Some([
        crate::WindowCommand::SetCursorVisible {
            id,
            visible: cursor.visible,
        },
        crate::WindowCommand::SetCursorGrab {
            id,
            mode: cursor.lock_mode,
        },
    ])
}

/// Tell the input API the cursor the primary window holds, so a request the
/// window refused does not persist as if it were applied, and the next one
/// starts from what the window last applied.
/// Return pending cursor shape/image commands for `id` when `CursorState`'s
/// resolved appearance differs from the window's current state.
pub fn take_input_cursor_appearance_commands(world: &mut World, id: crate::WindowId) -> Vec<crate::WindowCommand> {
    let current = window_cursor(world, id);
    let Some(mut cursor) = world.get_resource_mut::<CursorState>() else {
        return Vec::new();
    };
    let Some((icon, image)) = cursor.take_window_appearance(id.0) else {
        return Vec::new();
    };
    if let Some((cur_icon, cur_image)) = current
        && icon == cur_icon
        && image == cur_image
    {
        return Vec::new();
    }
    match image {
        Some(image) => vec![crate::WindowCommand::SetCursorImage { id, image }],
        None => vec![crate::WindowCommand::SetCursorIcon { id, icon }],
    }
}

/// Flush all dirty cursor appearance updates in [`CursorState`] onto [`WindowCommands`].
pub fn sync_input_cursor_commands(world: &mut World) {
    let entries = {
        let Some(mut cursor) = world.get_resource_mut::<CursorState>() else {
            return;
        };
        cursor.drain_window_appearances_with_dirty()
    };
    if entries.is_empty() {
        return;
    }
    let mut commands = Vec::new();
    for (window_id, icon, image, dirty) in entries {
        let id = crate::WindowId(window_id);
        match window_cursor(world, id) {
            Some((cur_icon, cur_image)) if icon == cur_icon && image == cur_image => continue,
            Some(_) => {}
            None if !dirty => continue,
            None => {}
        }
        match image {
            Some(image) => commands.push(crate::WindowCommand::SetCursorImage { id, image }),
            None => commands.push(crate::WindowCommand::SetCursorIcon { id, icon }),
        }
    }
    if !commands.is_empty()
        && let Some(mut queue) = world.get_resource_mut::<crate::WindowCommands>()
    {
        queue.queue.extend(commands);
    }
}

fn window_cursor(world: &World, window: crate::WindowId) -> Option<(CursorIcon, Option<WindowCursorImage>)> {
    let held = |state: &crate::WindowState| (state.cursor_icon, state.cursor_image.clone());
    if let Some(windows) = world.get_resource::<crate::Windows>()
        && let Some(state) = windows.get(window)
    {
        return Some(held(state));
    }
    world
        .get_resource::<crate::WindowState>()
        .filter(|state| state.id == window)
        .map(|state| held(&state))
}

/// Tell the input API the cursor the windows hold, so a request the
/// window refused does not persist as if it were applied, and the next one
/// starts from what the window last applied.
pub fn report_input_cursor(world: &mut World) {
    let primary = world.get_resource::<crate::WindowState>().map(|state| {
        (
            state.id,
            state.cursor_visible,
            state.cursor_grab,
            state.cursor_icon,
            state.cursor_image.clone(),
        )
    });
    let all: Vec<_> = world
        .get_resource::<crate::Windows>()
        .map(|windows| {
            windows
                .ids()
                .filter_map(|id| {
                    windows
                        .get(id)
                        .map(|state| (id.0, state.cursor_icon, state.cursor_image.clone()))
                })
                .collect()
        })
        .unwrap_or_default();
    let Some(mut cursor) = world.get_resource_mut::<CursorState>() else {
        return;
    };
    if let Some((id, visible, grab, icon, image)) = primary {
        cursor.visible = visible;
        cursor.lock_mode = grab;
        cursor.report_window_appearance(id.0, icon, image);
    }
    for (id, icon, image) in all {
        cursor.report_window_appearance(id, icon, image);
    }
}

impl crate::WindowCommand {
    pub fn pointer_operation(&self) -> Option<PointerOperation> {
        match self {
            Self::SetCursorVisible { visible, .. } => Some(PointerOperation::Visibility(*visible)),
            Self::SetCursorGrab { mode, .. } => Some(PointerOperation::Grab(*mode)),
            Self::SetCursorIcon {
                icon: CursorIcon::Hidden,
                ..
            } => Some(PointerOperation::Visibility(false)),
            Self::SetCursorIcon { icon, .. } => Some(PointerOperation::Icon {
                default: *icon == CursorIcon::Default,
            }),
            Self::SetCursorImage { .. } => Some(PointerOperation::CustomImage { reset: false }),
            _ => None,
        }
    }
}

/// The shape a window's pointer takes.
///
/// This is the engine's own closed set rather than a backend's: a backend maps
/// it onto whatever its platform calls the same shapes, so nothing above the
/// backend names a platform cursor. `Hidden` is one of the shapes, not the
/// absence of one, so a single decision covers everything the pointer looks
/// like -- and a window whose pointer is hidden for another reason keeps it
/// hidden, because only a change into or out of `Hidden` touches visibility.
#[cfg(test)]
#[path = "tests/cursor/mod.rs"]
mod tests;

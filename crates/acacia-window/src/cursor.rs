//! The shapes a window's pointer takes.

use acacia_ecs::World;
pub use acacia_input_core::cursor::{CursorIcon, CursorMode, CursorState, WindowCursorImage};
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
    /// Whether the pointer shows over this window: the window is asked to
    /// show it, and its shape is not [`CursorIcon::Hidden`].
    ///
    /// This is the one place that decides it, from what was last asked of
    /// each. Neither writes the other, so a pointer shows the same whichever
    /// was asked first, and a request that stands undoes nothing.
    pub fn shows_cursor(&self) -> bool {
        self.cursor_visible && self.cursor_icon != CursorIcon::Hidden
    }

    /// Record a pointer command the window applied. A command that is not
    /// about the pointer changes nothing.
    pub fn record_pointer_command(&mut self, command: &crate::WindowCommand) {
        use crate::WindowCommand;
        match command {
            WindowCommand::SetCursorVisible { visible, .. } => self.cursor_visible = *visible,
            WindowCommand::SetCursorGrab { mode, .. } => self.cursor_grab = *mode,
            WindowCommand::SetCursorIcon { icon, .. } => {
                self.cursor_icon = *icon;
                self.cursor_image = None;
            }
            WindowCommand::SetCursorImage { image, .. } => {
                self.cursor_icon = CursorIcon::Default;
                self.cursor_image = Some(image.clone());
            }
            _ => {}
        }
    }
}

/// Take the cursor the input API asked for since a window last applied one,
/// as the commands that apply it to window `id`.
pub fn take_input_cursor_request(world: &mut World, id: acacia_core::WindowId) -> Option<[crate::WindowCommand; 2]> {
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
pub fn take_input_cursor_appearance_commands(
    world: &mut World,
    id: acacia_core::WindowId,
) -> Vec<crate::WindowCommand> {
    let current = window_cursor(world, id);
    let Some(mut cursor) = world.get_resource_mut::<CursorState>() else {
        return Vec::new();
    };
    let Some((icon, image)) = cursor.take_window_appearance(id.value()) else {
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
        let id = acacia_core::engine::window_id_from_raw(window_id);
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

fn window_cursor(world: &World, window: acacia_core::WindowId) -> Option<(CursorIcon, Option<WindowCursorImage>)> {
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
                        .map(|state| (id.value(), state.cursor_icon, state.cursor_image.clone()))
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
        cursor.report_window_appearance(id.value(), icon, image);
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
            Self::SetCursorIcon { icon, .. } => Some(PointerOperation::for_icon(*icon)),
            Self::SetCursorImage { .. } => Some(PointerOperation::CustomImage { reset: false }),
            _ => None,
        }
    }
}

#[cfg(test)]
#[path = "tests/cursor/mod.rs"]
mod tests;

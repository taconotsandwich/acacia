//! The shapes a window's pointer takes.

use std::sync::Arc;

use acacia_ecs::World;
use acacia_input_core::cursor::{CursorLockMode as InputCursorLockMode, CursorState};

pub use acacia_input_core::pointer::{
    PointerCapabilities, PointerOperation, UnsupportedPointerOperation,
};

pub fn pointer_grab(mode: acacia_app::CursorLockMode) -> PointerOperation {
    use acacia_input_core::CursorLockMode;
    PointerOperation::Grab(match mode {
        acacia_app::CursorLockMode::None => CursorLockMode::None,
        acacia_app::CursorLockMode::Locked => CursorLockMode::Locked,
        acacia_app::CursorLockMode::Confined => CursorLockMode::Confined,
    })
}

impl crate::WindowDescriptor {
    pub fn validate_pointer(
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
                if *icon == WindowCursorIcon::Hidden {
                    self.cursor_visible = false;
                } else if self.cursor_icon == WindowCursorIcon::Hidden {
                    self.cursor_visible = true;
                }
                self.cursor_icon = *icon;
                self.cursor_image = None;
            }
            WindowCommand::SetCursorImage { image, .. } => {
                if self.cursor_icon == WindowCursorIcon::Hidden {
                    self.cursor_visible = true;
                }
                self.cursor_icon = WindowCursorIcon::Default;
                self.cursor_image = Some(image.clone());
            }
            _ => {}
        }
    }
}

/// Take the cursor the input API asked for since a window last applied one,
/// as the commands that apply it to window `id`.
pub fn take_input_cursor_request(
    world: &mut World,
    id: crate::WindowId,
) -> Option<[crate::WindowCommand; 2]> {
    let cursor = world
        .get_resource_mut::<CursorState>()
        .filter(|cursor| cursor.dirty)?;
    cursor.dirty = false;
    let mode = match cursor.lock_mode {
        InputCursorLockMode::None => acacia_app::CursorLockMode::None,
        InputCursorLockMode::Locked => acacia_app::CursorLockMode::Locked,
        InputCursorLockMode::Confined => acacia_app::CursorLockMode::Confined,
    };
    Some([
        crate::WindowCommand::SetCursorVisible {
            id,
            visible: cursor.visible,
        },
        crate::WindowCommand::SetCursorGrab { id, mode },
    ])
}

/// Tell the input API the cursor the primary window holds, so a request the
/// window refused does not persist as if it were applied, and the next one
/// starts from what the window last applied.
pub fn report_input_cursor(world: &mut World) {
    let Some((visible, grab)) = world
        .get_resource::<crate::WindowState>()
        .map(|state| (state.cursor_visible, state.cursor_grab))
    else {
        return;
    };
    let Some(cursor) = world.get_resource_mut::<CursorState>() else {
        return;
    };
    cursor.visible = visible;
    cursor.lock_mode = match grab {
        acacia_app::CursorLockMode::None => InputCursorLockMode::None,
        acacia_app::CursorLockMode::Locked => InputCursorLockMode::Locked,
        acacia_app::CursorLockMode::Confined => InputCursorLockMode::Confined,
    };
}

impl crate::WindowCommand {
    pub fn pointer_operation(&self) -> Option<PointerOperation> {
        match self {
            Self::SetCursorVisible { visible, .. } => Some(PointerOperation::Visibility(*visible)),
            Self::SetCursorGrab { mode, .. } => Some(pointer_grab(*mode)),
            Self::SetCursorIcon {
                icon: WindowCursorIcon::Hidden,
                ..
            } => Some(PointerOperation::Visibility(false)),
            Self::SetCursorIcon { icon, .. } => Some(PointerOperation::Icon {
                default: *icon == WindowCursorIcon::Default,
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
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WindowCursorIcon {
    #[default]
    Default,
    Pointer,
    Text,
    Crosshair,
    Move,
    Grab,
    Grabbing,
    NotAllowed,
    Wait,
    Progress,
    Help,
    EwResize,
    NsResize,
    NeswResize,
    NwseResize,
    ColResize,
    RowResize,
    Hidden,
}

/// A picture a window's pointer takes instead of one of the
/// [`WindowCursorIcon`] shapes.
///
/// The pixels are straight-alpha RGBA8, rows top to bottom, which is what the
/// platforms take a cursor in. The hotspot is the pixel that points, counted
/// from the top-left corner. [`WindowCursorImage::new`] is the way to build
/// one: it refuses what no platform would show and keeps the hotspot on the
/// picture, so a backend can hand the result over unchecked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowCursorImage {
    pub rgba: Arc<[u8]>,
    pub width: u16,
    pub height: u16,
    pub hotspot: [u16; 2],
}

impl WindowCursorImage {
    /// The widest and tallest picture a cursor may be. Platforms differ in
    /// what they draw past this, so the engine promises no more than it.
    pub const MAX_SIZE: u16 = 256;

    /// A cursor picture, or `None` when it is empty, larger than
    /// [`Self::MAX_SIZE`] on a side, or `rgba` does not hold exactly four
    /// bytes for each pixel. A hotspot off the picture moves to its nearest
    /// edge.
    pub fn new(rgba: Arc<[u8]>, width: u16, height: u16, hotspot: [u16; 2]) -> Option<Self> {
        let sized = (1..=Self::MAX_SIZE).contains(&width) && (1..=Self::MAX_SIZE).contains(&height);
        if !sized || rgba.len() != usize::from(width) * usize::from(height) * 4 {
            return None;
        }
        Some(Self {
            rgba,
            width,
            height,
            hotspot: [hotspot[0].min(width - 1), hotspot[1].min(height - 1)],
        })
    }
}

#[cfg(test)]
#[path = "tests/cursor/mod.rs"]
mod tests;

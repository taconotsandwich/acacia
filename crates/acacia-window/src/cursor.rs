//! The shapes a window's pointer takes.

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
        capabilities.action(pointer_grab(self.cursor_grab))?;
        Ok(())
    }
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

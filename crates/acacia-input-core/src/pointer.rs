use acacia_core::CursorLockMode;

use crate::cursor::CursorIcon;

/// Identity of one pointer on a window.
///
/// A platform reports at most one mouse cursor per window; touch contacts and
/// pens carry their own identities and never collapse onto the mouse.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PointerId(pub u64);

impl PointerId {
    /// The system mouse cursor.
    pub const MOUSE: Self = Self(0);

    /// Whether this is the system mouse cursor.
    pub fn is_mouse(self) -> bool {
        self == Self::MOUSE
    }
}

/// Pointer controls provided by the installed window backend, not whether a
/// mouse is currently connected. An absent backend supports only defaults.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct PointerCapabilities {
    pub visibility: bool,
    pub icons: bool,
    pub locked: bool,
    pub confined: bool,
    pub click_through: bool,
    pub custom_images: bool,
}

impl acacia_ecs::Resource for PointerCapabilities {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerOperation {
    Visibility(bool),
    Grab(CursorLockMode),
    ClickThrough(bool),
    /// Whether the requested icon is the default OS shape.
    Icon {
        default: bool,
    },
    /// Whether this restores the default cursor rather than setting an image.
    CustomImage {
        reset: bool,
    },
}

impl PointerOperation {
    /// What showing `icon` asks of the pointer: hiding it for
    /// [`CursorIcon::Hidden`], which a platform takes as a visibility call,
    /// and a shape for every other icon.
    pub fn for_icon(icon: CursorIcon) -> Self {
        match icon {
            CursorIcon::Hidden => Self::Visibility(false),
            icon => Self::Icon {
                default: icon == CursorIcon::Default,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerAction {
    Apply,
    /// The default already holds on a backend without this control.
    Unchanged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("pointer operation {0:?} is not supported by this window backend")]
pub struct UnsupportedPointerOperation(pub PointerOperation);

impl PointerCapabilities {
    pub fn action(self, operation: PointerOperation) -> Result<PointerAction, UnsupportedPointerOperation> {
        let (supported, default) = match operation {
            PointerOperation::Visibility(visible) => (self.visibility, visible),
            PointerOperation::Grab(mode) => (
                match mode {
                    CursorLockMode::None => self.locked || self.confined,
                    CursorLockMode::Locked => self.locked,
                    CursorLockMode::Confined => self.confined,
                    _ => false,
                },
                mode == CursorLockMode::None,
            ),
            PointerOperation::ClickThrough(enabled) => (self.click_through, !enabled),
            PointerOperation::Icon { default } => (self.icons, default),
            PointerOperation::CustomImage { reset } => (self.custom_images, reset),
        };
        if supported {
            Ok(PointerAction::Apply)
        } else if default {
            Ok(PointerAction::Unchanged)
        } else {
            Err(UnsupportedPointerOperation(operation))
        }
    }
}

#[cfg(test)]
#[path = "tests/pointer/mod.rs"]
mod tests;

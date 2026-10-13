use crate::CursorLockMode;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerAction {
    Apply,
    /// The default already holds on a backend without this control.
    Unchanged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnsupportedPointerOperation(pub PointerOperation);

impl std::fmt::Display for UnsupportedPointerOperation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "pointer operation {:?} is not supported by this window backend",
            self.0
        )
    }
}

impl std::error::Error for UnsupportedPointerOperation {}

impl PointerCapabilities {
    pub fn action(
        self,
        operation: PointerOperation,
    ) -> Result<PointerAction, UnsupportedPointerOperation> {
        let (supported, default) = match operation {
            PointerOperation::Visibility(visible) => (self.visibility, visible),
            PointerOperation::Grab(mode) => (
                match mode {
                    CursorLockMode::None => self.locked || self.confined,
                    CursorLockMode::Locked => self.locked,
                    CursorLockMode::Confined => self.confined,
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
mod tests {
    use super::*;

    #[test]
    fn defaults_do_not_call_a_backend_without_pointer_controls() {
        for operation in [
            PointerOperation::Visibility(true),
            PointerOperation::Grab(CursorLockMode::None),
            PointerOperation::ClickThrough(false),
            PointerOperation::Icon { default: true },
            PointerOperation::CustomImage { reset: true },
        ] {
            assert_eq!(
                PointerCapabilities::default().action(operation),
                Ok(PointerAction::Unchanged)
            );
        }
    }

    #[test]
    fn explicit_requests_require_their_backend_capability() {
        for operation in [
            PointerOperation::Visibility(false),
            PointerOperation::Grab(CursorLockMode::Locked),
            PointerOperation::Grab(CursorLockMode::Confined),
            PointerOperation::ClickThrough(true),
            PointerOperation::Icon { default: false },
            PointerOperation::CustomImage { reset: false },
        ] {
            assert_eq!(
                PointerCapabilities::default().action(operation),
                Err(UnsupportedPointerOperation(operation))
            );
        }
        let capabilities = PointerCapabilities {
            locked: true,
            ..Default::default()
        };
        assert_eq!(
            capabilities.action(PointerOperation::Grab(CursorLockMode::Locked)),
            Ok(PointerAction::Apply)
        );
        assert_eq!(
            capabilities.action(PointerOperation::Grab(CursorLockMode::None)),
            Ok(PointerAction::Apply)
        );
        assert!(capabilities
            .action(PointerOperation::Grab(CursorLockMode::Confined))
            .is_err());
    }
}

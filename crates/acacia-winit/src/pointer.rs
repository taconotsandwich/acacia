use acacia_input_core::pointer::{PointerAction, PointerCapabilities, PointerOperation};

pub(crate) const fn capabilities() -> PointerCapabilities {
    let desktop_pointer = !cfg!(any(target_os = "ios", target_os = "android"));
    PointerCapabilities {
        visibility: desktop_pointer,
        icons: desktop_pointer,
        locked: desktop_pointer,
        confined: desktop_pointer && !cfg!(any(target_os = "macos", target_arch = "wasm32")),
        click_through: desktop_pointer && !cfg!(target_arch = "wasm32"),
        // CursorState stores image requests, but this backend does not yet
        // upload or render them. Do not advertise an unimplemented operation.
        custom_images: false,
    }
}

pub(crate) fn apply(
    capabilities: PointerCapabilities,
    operation: PointerOperation,
    native: impl FnOnce() -> Result<(), winit::error::ExternalError>,
) -> Result<(), String> {
    match capabilities
        .action(operation)
        .map_err(|error| error.to_string())?
    {
        PointerAction::Unchanged => Ok(()),
        PointerAction::Apply => native().map_err(|error| error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_input_core::CursorLockMode;

    #[test]
    fn unsupported_backend_defaults_never_reach_native_setters() {
        for operation in [
            PointerOperation::Visibility(true),
            PointerOperation::Grab(CursorLockMode::None),
            PointerOperation::ClickThrough(false),
        ] {
            apply(PointerCapabilities::default(), operation, || {
                panic!("unsupported setter called")
            })
            .unwrap();
        }
    }

    #[test]
    fn explicit_unsupported_requests_fail_before_native_calls() {
        assert!(apply(
            PointerCapabilities::default(),
            PointerOperation::Grab(CursorLockMode::Locked),
            || panic!("unsupported setter called")
        )
        .is_err());
    }

    #[test]
    fn supported_native_failures_are_not_treated_as_success() {
        let capabilities = PointerCapabilities {
            locked: true,
            ..Default::default()
        };
        let result = apply(
            capabilities,
            PointerOperation::Grab(CursorLockMode::Locked),
            || Err(winit::error::ExternalError::Ignored),
        );
        assert!(result.is_err());
        assert!(apply(
            capabilities,
            PointerOperation::Grab(CursorLockMode::Locked),
            || Ok(())
        )
        .is_ok());
    }
}

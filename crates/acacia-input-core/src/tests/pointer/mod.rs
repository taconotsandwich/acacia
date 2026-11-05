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
    assert!(
        capabilities
            .action(PointerOperation::Grab(CursorLockMode::Confined))
            .is_err()
    );
}

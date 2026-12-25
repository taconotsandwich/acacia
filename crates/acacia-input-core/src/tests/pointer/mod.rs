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

/// Hiding the pointer is a visibility call to a platform and every other
/// shape an icon call, of which only the default is one a backend without
/// icons already shows.
#[test]
fn an_icon_asks_for_visibility_only_when_it_hides() {
    for &icon in CursorIcon::ALL {
        let expected = match icon {
            CursorIcon::Hidden => PointerOperation::Visibility(false),
            CursorIcon::Default => PointerOperation::Icon { default: true },
            _ => PointerOperation::Icon { default: false },
        };
        assert_eq!(PointerOperation::for_icon(icon), expected, "{icon:?}");
    }
}

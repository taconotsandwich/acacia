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
    assert!(
        apply(
            PointerCapabilities::default(),
            PointerOperation::Grab(CursorLockMode::Locked),
            || panic!("unsupported setter called")
        )
        .is_err()
    );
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
    assert!(
        apply(
            capabilities,
            PointerOperation::Grab(CursorLockMode::Locked),
            || Ok(())
        )
        .is_ok()
    );
}

#[test]
fn refused_lock_reports_the_applied_mode() {
    use acacia_app::CursorLockMode as Lock;
    let capabilities = PointerCapabilities {
        locked: true,
        confined: true,
        ..Default::default()
    };
    let mut attempts = Vec::new();
    let applied = apply_grab(capabilities, Lock::Locked, |mode| {
        attempts.push(mode);
        if mode == Lock::Locked {
            Err(winit::error::ExternalError::Ignored)
        } else {
            Ok(())
        }
    });
    assert_eq!(
        applied,
        Lock::Confined,
        "a refused lock falls back to confinement"
    );
    assert_eq!(attempts, [Lock::Locked, Lock::Confined]);
    let applied = apply_grab(capabilities, Lock::Locked, |_| {
        Err(winit::error::ExternalError::Ignored)
    });
    assert_eq!(applied, Lock::None);
    assert_eq!(
        apply_grab(PointerCapabilities::default(), Lock::Locked, |_| panic!(
            "unsupported native setter called"
        )),
        Lock::None
    );
}

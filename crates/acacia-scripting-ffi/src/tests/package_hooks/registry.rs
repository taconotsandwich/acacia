use super::Registry;

#[test]
fn administrative_resets_preserve_order_and_propagate_the_first_error() {
    use crate::package_hooks::{AdministrativeResetError, AdministrativeResets};
    use std::error::Error as _;
    use std::sync::Mutex;
    static CALLS: Mutex<Vec<u32>> = Mutex::new(Vec::new());
    struct First;
    struct Failing;
    struct Last;

    let hooks = AdministrativeResets::new();
    hooks.register::<First>(|| {
        CALLS.lock().unwrap().push(1);
        Ok(())
    });
    hooks.register::<Failing>(|| {
        CALLS.lock().unwrap().push(2);
        Err(AdministrativeResetError::LockPoisoned { resource: "test reset" })
    });
    hooks.register::<Last>(|| {
        CALLS.lock().unwrap().push(3);
        Ok(())
    });

    let error = hooks.run().unwrap_err();
    assert!(matches!(
        error,
        AdministrativeResetError::LockPoisoned { resource: "test reset" }
    ));
    assert!(error.source().is_none());
    assert_eq!(*CALLS.lock().unwrap(), vec![1, 2]);
    assert!(AdministrativeResets::new().run().is_ok());
}

#[test]
fn package_callbacks_keep_registration_order_and_run_outside_the_lock() {
    struct First;
    struct Second;
    struct Third;

    let registry = Registry::<u32>::new();
    registry.register::<First>(1);
    registry.register::<Second>(2);
    registry.register::<First>(1);
    let callbacks = registry.callbacks();
    registry.register::<Third>(3);

    assert_eq!(callbacks, vec![1, 2]);
    assert_eq!(registry.callbacks(), vec![1, 2, 3]);
}

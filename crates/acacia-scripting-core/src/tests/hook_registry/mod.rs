use super::Registry;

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

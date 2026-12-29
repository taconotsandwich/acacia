use super::support::*;

#[test]
fn deferred_collection_without_dispatcher_preserves_handles_and_epoch() {
    let mut fixture = Fixture::new(false);
    let reference_id = install_reference_handle(&mut fixture);
    let before = fixture.world.resource::<ScriptStorageEpoch>().get();

    let error = crate::ffi::script::collect_deferred_script_references_from_world(&mut fixture.world, fixture.entity)
        .unwrap_err();

    assert!(
        matches!(
            error,
            crate::ffi::script::DeferredReferenceCollectionError::MissingManagedDispatchCallback
        ),
        "{error}"
    );
    assert_eq!(fixture.world.resource::<ScriptStorageEpoch>().get(), before);
    assert_eq!(
        fixture
            .world
            .get_component::<ScriptReferenceTable>(fixture.entity)
            .unwrap()
            .get(reference_id)
            .unwrap()
            .gc_handle(),
        GCHandle(0xfeed)
    );
}

#[test]
fn global_drain_without_dispatcher_preserves_handles_and_epoch() {
    let mut fixture = Fixture::new(false);
    let reference_id = install_reference_handle(&mut fixture);
    let before = fixture.world.resource::<ScriptStorageEpoch>().get();

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        acacia_scripting_core::script_teardown::drain_all_reference_handles(&mut fixture.world)
    }));

    assert!(result.is_err());
    assert_eq!(fixture.world.resource::<ScriptStorageEpoch>().get(), before);
    assert_eq!(
        fixture
            .world
            .get_component::<ScriptReferenceTable>(fixture.entity)
            .unwrap()
            .get(reference_id)
            .unwrap()
            .gc_handle(),
        GCHandle(0xfeed)
    );
}

#[test]
fn deferred_collection_advances_epoch_before_sweep_and_retirement_dispatch() {
    let mut fixture = Fixture::new(false);
    let reference_id = install_retirement_capture(&mut fixture);
    let before = fixture.world.resource::<ScriptStorageEpoch>().get();

    assert_eq!(
        crate::ffi::script::collect_deferred_script_references_from_world(&mut fixture.world, fixture.entity,).unwrap(),
        1
    );

    assert_retirement_epoch_advanced(&fixture, before);
    assert!(
        fixture
            .world
            .get_component::<ScriptReferenceTable>(fixture.entity)
            .unwrap()
            .get(reference_id)
            .is_none()
    );
}

/// The capture takes exactly one retirement a packet, so it also holds that a
/// row without a handle is not among them.
#[test]
fn deferred_collection_retires_only_the_rows_that_hold_a_handle() {
    let mut fixture = Fixture::new(false);
    install_retirement_capture(&mut fixture);
    fixture.insert_reference();
    let before = fixture.world.resource::<ScriptStorageEpoch>().get();

    assert_eq!(
        crate::ffi::script::collect_deferred_script_references_from_world(&mut fixture.world, fixture.entity).unwrap(),
        2
    );
    assert_retirement_epoch_advanced(&fixture, before);

    fixture.insert_reference();
    RETIREMENT_DISPATCH_EPOCH.with(|epoch| epoch.set(0));

    assert_eq!(
        crate::ffi::script::collect_deferred_script_references_from_world(&mut fixture.world, fixture.entity).unwrap(),
        1
    );
    assert_eq!(
        fixture
            .world
            .get_component::<ScriptReferenceTable>(fixture.entity)
            .unwrap()
            .iter()
            .count(),
        0
    );
    RETIREMENT_DISPATCH_EPOCH.with(|epoch| assert_eq!(epoch.get(), 0, "C# is asked for nothing"));
}

#[test]
fn global_reference_drain_advances_epoch_before_retirement_dispatch() {
    let mut fixture = Fixture::new(false);
    let reference_id = install_retirement_capture(&mut fixture);
    let before = fixture.world.resource::<ScriptStorageEpoch>().get();

    assert_eq!(
        acacia_scripting_core::script_teardown::drain_all_reference_handles(&mut fixture.world).unwrap(),
        1
    );

    assert_retirement_epoch_advanced(&fixture, before);
    assert_eq!(
        fixture
            .world
            .get_component::<ScriptReferenceTable>(fixture.entity)
            .unwrap()
            .get(reference_id)
            .unwrap()
            .gc_handle(),
        GCHandle(0)
    );
}

#[test]
fn entity_reference_teardown_advances_epoch_before_retirement_dispatch() {
    let mut fixture = Fixture::new(false);
    install_retirement_capture(&mut fixture);
    let before = fixture.world.resource::<ScriptStorageEpoch>().get();

    acacia_scripting_core::script_teardown::fire_entity_reference_teardown(&mut fixture.world, fixture.entity).unwrap();

    assert_retirement_epoch_advanced(&fixture, before);
    assert!(
        fixture
            .world
            .get_component::<ScriptReferenceTable>(fixture.entity)
            .is_none()
    );
}

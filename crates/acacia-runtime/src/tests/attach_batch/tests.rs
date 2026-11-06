use super::*;

#[test]
fn attach_batch_defers_awake_collection_until_all_script_roots_are_attached() {
    use std::sync::atomic::Ordering;

    let _serial = ATTACH_BATCH_TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let (mut world, entity) = setup_attach_batch_reference_world();
    let report = attach_pending_managed_scripts_report(&mut world);

    assert_eq!(report.attempted, 2);
    assert_eq!(report.attached, 2);
    assert_eq!(report.failed, 0, "{:?}", report.failed_details);
    assert_eq!(
        ATTACH_BATCH_EARLY_STATUS.load(Ordering::SeqCst),
        acacia_scripting_core::StatusCode::Ok as u32
    );
    assert_eq!(ATTACH_BATCH_EARLY_COUNT.load(Ordering::SeqCst), 0);
    assert!(
        world
            .get_component::<acacia_scripting_core::PendingScriptFields>(entity)
            .is_none()
    );

    {
        let table = world
            .get_component::<acacia_scripting_core::ScriptReferenceTable>(entity)
            .unwrap();
        for id in [1, 2] {
            assert!(
                table
                    .get(acacia_scripting_core::ReferenceId::new(id).unwrap())
                    .is_some()
            );
        }
        for id in [3, 4] {
            assert!(
                table
                    .get(acacia_scripting_core::ReferenceId::new(id).unwrap())
                    .is_none()
            );
        }
    }
    assert_eq!(ATTACH_BATCH_COLLECTED.lock().unwrap().as_slice(), [3, 4]);

    let script_b =
        acacia_scripting_core::ScriptTypeId(script_type_id_from_name(ATTACH_BATCH_SCRIPT_B));
    world
        .resource_mut::<acacia_scripting_core::ManagedScriptStore>()
        .fixed_fields_mut(entity, script_b)
        .unwrap()
        .fill(0);
    ATTACH_BATCH_COLLECTED.lock().unwrap().clear();
    let count = acacia_script_cs::ffi::script::collect_deferred_script_references_from_world(
        &mut world, entity,
    )
    .unwrap();
    assert_eq!(count, 2);
    assert_eq!(ATTACH_BATCH_COLLECTED.lock().unwrap().as_slice(), [1, 2]);
}

#[test]
fn attach_batch_collection_callback_failure_is_not_retried() {
    use std::sync::atomic::Ordering;

    let _serial = ATTACH_BATCH_TEST_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let (mut world, entity) = setup_attach_batch_reference_world();
    ATTACH_BATCH_REJECT_COLLECTION.store(true, Ordering::SeqCst);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        attach_pending_managed_scripts_report(&mut world)
    }));
    assert!(result.is_err());
    assert!(
        world
            .get_component::<acacia_scripting_core::PendingScriptFields>(entity)
            .is_none()
    );
    {
        let table = world
            .get_component::<acacia_scripting_core::ScriptReferenceTable>(entity)
            .unwrap();
        assert_eq!(table.len(), 2);
        assert!(
            table
                .get(acacia_scripting_core::ReferenceId::new(3).unwrap())
                .is_none()
        );
    }
    assert_eq!(ATTACH_BATCH_ENTER_CALLS.load(Ordering::SeqCst), 1);
    assert_eq!(ATTACH_BATCH_DISPATCH_CALLS.load(Ordering::SeqCst), 4);

    assert_eq!(
        ATTACH_BATCH_RESPONSE_PTR.load(Ordering::SeqCst),
        0,
        "the managed Enter response must be freed while unwinding"
    );

    let retry = attach_pending_managed_scripts_report(&mut world);
    assert_eq!(retry, Default::default());
    assert_eq!(ATTACH_BATCH_ENTER_CALLS.load(Ordering::SeqCst), 1);
    assert_eq!(ATTACH_BATCH_DISPATCH_CALLS.load(Ordering::SeqCst), 4);
}

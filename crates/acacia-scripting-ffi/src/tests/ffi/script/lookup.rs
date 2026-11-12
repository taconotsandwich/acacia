use super::support::*;

#[test]
fn collect_handles_finds_script_immediately_after_attach() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        register_type(TYPE_ID);
        let entity = acacia_entity_create();
        // The exact seam: attach has just returned, no dispatch tick has run, yet the
        // slot -- and therefore the managed handle -- is already findable.
        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
            StatusCode::Ok
        );

        let (status, handles) = collect_handles(entity);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            handles,
            vec![GC_HANDLE.0],
            "the freshly attached script's handle is found with no dispatch in between"
        );
    })
    .expect("no world is bound");
}

#[test]
fn collect_handles_orders_multiple_scripts_by_execution_order() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        const TYPE_A: FfiScriptTypeId = FfiScriptTypeId(42);
        const TYPE_B: FfiScriptTypeId = FfiScriptTypeId(43);
        const GC_A: FfiGCHandle = FfiGCHandle(0xA11CE);
        const GC_B: FfiGCHandle = FfiGCHandle(0xB0B);

        assert_eq!(register_named_type(TYPE_A, "ScriptA"), StatusCode::Ok);
        assert_eq!(register_named_type(TYPE_B, "ScriptB"), StatusCode::Ok);
        // B runs before A; the lookup must observe them in that same dispatch order.
        assert_eq!(
            acacia_script_set_execution_order(TYPE_A, 10),
            StatusCode::Ok
        );
        assert_eq!(acacia_script_set_execution_order(TYPE_B, 5), StatusCode::Ok);

        let entity = acacia_entity_create();
        assert_eq!(acacia_script_attach(entity, TYPE_A, GC_A), StatusCode::Ok);
        assert_eq!(acacia_script_attach(entity, TYPE_B, GC_B), StatusCode::Ok);

        let (status, handles) = collect_handles(entity);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            handles,
            vec![GC_B.0, GC_A.0],
            "scripts are returned in ascending execution order, matching dispatch"
        );
    })
    .expect("no world is bound");
}

#[test]
fn collect_handles_two_call_contract_reports_total_and_truncates() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        const TYPE_A: FfiScriptTypeId = FfiScriptTypeId(42);
        const TYPE_B: FfiScriptTypeId = FfiScriptTypeId(43);
        const GC_A: FfiGCHandle = FfiGCHandle(0xA11CE);
        const GC_B: FfiGCHandle = FfiGCHandle(0xB0B);

        assert_eq!(register_named_type(TYPE_A, "ScriptA"), StatusCode::Ok);
        assert_eq!(register_named_type(TYPE_B, "ScriptB"), StatusCode::Ok);
        assert_eq!(
            acacia_script_set_execution_order(TYPE_A, 10),
            StatusCode::Ok
        );
        assert_eq!(acacia_script_set_execution_order(TYPE_B, 5), StatusCode::Ok);

        let entity = acacia_entity_create();
        assert_eq!(acacia_script_attach(entity, TYPE_A, GC_A), StatusCode::Ok);
        assert_eq!(acacia_script_attach(entity, TYPE_B, GC_B), StatusCode::Ok);

        // Count-only probe: null buffer, zero capacity.
        let mut count = -1i32;
        assert_eq!(
            // SAFETY: the `# Safety` contract allows a null `out_handles`, which is never written
            // with capacity 0, and `out_count` is `&mut count`, a live, aligned i32 local.
            unsafe { acacia_script_collect_handles(entity, std::ptr::null_mut(), 0, &mut count) },
            StatusCode::Ok
        );
        assert_eq!(count, 2, "the count probe reports the true total");

        // Undersized buffer: reports the full total but writes only `capacity` handles.
        let mut buf = [0u64; 1];
        let mut filled = 0i32;
        assert_eq!(
            // SAFETY: `buf` is a live one-element u64 array on this frame and its length 1 is
            // passed as `capacity`, and `out_count` is `&mut filled`, a live, aligned i32 local, so
            // the export writes at most one handle into owned storage.
            unsafe { acacia_script_collect_handles(entity, buf.as_mut_ptr(), 1, &mut filled) },
            StatusCode::Ok
        );
        assert_eq!(
            filled, 2,
            "out_count is the total even when capacity is smaller"
        );
        assert_eq!(
            buf[0], GC_B.0,
            "the first dispatch-order handle is the one written into the short buffer"
        );
    })
    .expect("no world is bound");
}

#[test]
fn collect_handles_after_clone_finds_only_the_fresh_shell() {
    let mut world = setup_world_with_lifecycle();
    world.insert_resource(speed_field_map());
    enter_world(&mut world, |scope| {
        assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

        let source = scope.with_mut(|world| attach_scripted_entity(world, GC_HANDLE, "3.5"));
        let clone = scope.with_mut(|world| {
            world
                .clone_entity_recursive(acacia_core::Entity::from(source), None)
                .expect("clone succeeds")
        });

        // Right after cloning the clone carries a neutralized (pending) slot, not a
        // live managed handle, so it must resolve to nothing -- it never aliases the
        // source's instance.
        let (status, clone_handles) = collect_handles(FfiEntity::from(clone));
        assert_eq!(status, StatusCode::Ok);
        assert!(
            clone_handles.is_empty(),
            "a freshly cloned entity has no live managed handle until it is re-shelled"
        );
        // The source still resolves to its own untouched handle.
        let (_, src_handles) = collect_handles(source);
        assert_eq!(src_handles, vec![GC_HANDLE.0]);

        // The runtime pending-attach pass gives the clone a fresh managed shell; the
        // lookup then finds THAT handle, never the source's.
        const CLONE_GC: FfiGCHandle = FfiGCHandle(0xC10E);
        assert_eq!(
            acacia_script_attach(FfiEntity::from(clone), TYPE_ID, CLONE_GC),
            StatusCode::Ok
        );
        let (_, reshelled) = collect_handles(FfiEntity::from(clone));
        assert_eq!(
            reshelled,
            vec![CLONE_GC.0],
            "after re-shelling, the clone resolves to its own fresh handle"
        );
        let (_, src_after) = collect_handles(source);
        assert_eq!(
            src_after,
            vec![GC_HANDLE.0],
            "the source's handle is unaffected by the clone's re-shell"
        );
    })
    .expect("no world is bound");
}

#[test]
fn collect_handles_after_despawn_reports_entity_dead() {
    let mut world = setup_world_with_lifecycle();
    enter_world(&mut world, |scope| {
        register_type(TYPE_ID);
        let entity = acacia_entity_create();
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE);

        // Despawn runs the real teardown observer and removes the entity's storage.
        assert_eq!(acacia_entity_destroy(entity), StatusCode::Ok);
        scope.with_mut(|world| assert!(!world.is_alive(acacia_core::Entity::from(entity))));

        let mut count = 9i32;
        let status =
            // SAFETY: `out_handles` is null, which the `# Safety` contract allows and capacity 0
            // never writes, and `out_count` is `&mut count`, a live, aligned i32 local that the
            // export zeroes before the dead-entity check.
            unsafe { acacia_script_collect_handles(entity, std::ptr::null_mut(), 0, &mut count) };
        assert_eq!(status, StatusCode::EntityDead);
        assert_eq!(
            count, 0,
            "a dead entity yields no handles and a zeroed count"
        );
    })
    .expect("no world is bound");
}

#[test]
fn collect_handles_off_thread_reports_internal_error() {
    // No world pointer installed: this models a lookup from off the engine's
    // script thread. The contract is empty + non-Ok, never a crash.
    let mut count = 7i32;
    let status =
        // SAFETY: `out_handles` is null, which the `# Safety` contract allows, and `out_count` is
        // `&mut count`, a live, aligned i32 local; with no world bound the export only zeroes the
        // count.
        unsafe { acacia_script_collect_handles(FfiEntity(1), std::ptr::null_mut(), 0, &mut count) };
    assert_eq!(status, StatusCode::InternalError);
    assert_eq!(count, 0, "out_count is zeroed even on the no-world path");
}

#[test]
fn collect_handles_null_out_count_reports_invalid_argument() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        // SAFETY: the `# Safety` contract explicitly allows a null `out_count` (and a null
        // `out_handles`); the export rejects the null count with `InvalidArgument` before touching
        // any memory.
        let status = unsafe {
            acacia_script_collect_handles(
                FfiEntity(1),
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn collect_handles_no_script_type_map_is_empty_success() {
    // A world with no managed script runtime (no `ScriptTypeMap`) has no scripts
    // to find: an empty success, not an error.
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let mut count = 3i32;
        let status =
            // SAFETY: `out_handles` is null, which the `# Safety` contract allows and capacity 0
            // never writes, and `out_count` is `&mut count`, a live, aligned i32 local.
            unsafe { acacia_script_collect_handles(entity, std::ptr::null_mut(), 0, &mut count) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(count, 0);
    })
    .expect("no world is bound");
}

#[test]
fn collect_handles_skips_detached_script() {
    let mut world = setup_world_with_lifecycle();
    enter_world(&mut world, |_| {
        register_type(TYPE_ID);
        let entity = acacia_entity_create();
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
        assert_eq!(collect_handles(entity).1, vec![GC_HANDLE.0]);

        // Detaching removes the slot; the still-alive entity now resolves to nothing.
        assert_eq!(acacia_script_detach(entity, TYPE_ID), StatusCode::Ok);
        let (status, handles) = collect_handles(entity);
        assert_eq!(status, StatusCode::Ok);
        assert!(
            handles.is_empty(),
            "a detached script is no longer findable, though its entity lives on"
        );
    })
    .expect("no world is bound");
}

#[test]
fn collect_handles_skips_raw_removed_script_before_phase_refresh() {
    let mut world = setup_world_with_lifecycle();
    enter_world(&mut world, |scope| {
        register_type(TYPE_ID);
        let entity = acacia_entity_create();
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
        scope.with_mut(|world| crate::systems::script_update(world, 0.0));
        scope.with_mut(|world| {
            assert_eq!(
                world
                    .resource::<crate::systems::ScriptDispatchIndex>()
                    .len(),
                1
            );
        });

        scope.with_mut(|world| {
            assert!(
                world
                    .resource_mut::<ManagedScriptStore>()
                    .remove(acacia_core::Entity::from(entity), ScriptTypeId(TYPE_ID.0),)
                    .is_some()
            );
        });

        let (status, handles) = collect_handles(entity);
        assert_eq!(status, StatusCode::Ok);
        assert!(handles.is_empty());
    })
    .expect("no world is bound");
}

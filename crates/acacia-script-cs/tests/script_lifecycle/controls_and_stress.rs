#[test]
fn enabled_setter_defers_reentrant_controls_and_preserves_hierarchy_enable_token() {
    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";

    // SAFETY: `CreateEnabledLifecycleScript` is an `[UnmanagedCallersOnly]`
    // method with exactly this signature, takes only plain values, and the
    // shared runtime stays loaded.
    let create: extern "C" fn() -> u64 = unsafe {
        runtime.get_function_pointer(&assembly_dll, helper_type, "CreateEnabledLifecycleScript")
    }
    .expect("CreateEnabledLifecycleScript must be resolvable");
    // SAFETY: `ResetEnabledLifecycleScript` is an `[UnmanagedCallersOnly]`
    // method with exactly this signature, takes only plain values, and the
    // shared runtime stays loaded.
    let reset: extern "C" fn() = unsafe {
        runtime.get_function_pointer(&assembly_dll, helper_type, "ResetEnabledLifecycleScript")
    }
    .expect("ResetEnabledLifecycleScript must be resolvable");
    // SAFETY: `EnabledLifecycleScriptCounts` is an `[UnmanagedCallersOnly]`
    // method with exactly this signature, takes only plain values, and the
    // shared runtime stays loaded.
    let counts: extern "C" fn() -> u64 = unsafe {
        runtime.get_function_pointer(&assembly_dll, helper_type, "EnabledLifecycleScriptCounts")
    }
    .expect("EnabledLifecycleScriptCounts must be resolvable");
    // SAFETY: `SetEnabledLifecycleScriptEnabled` is an `[UnmanagedCallersOnly]`
    // method with exactly this signature, takes only plain values, and the
    // shared runtime stays loaded.
    let set_enabled: extern "C" fn(u64, i32) -> i32 = unsafe {
        runtime.get_function_pointer(
            &assembly_dll,
            helper_type,
            "SetEnabledLifecycleScriptEnabled",
        )
    }
    .expect("SetEnabledLifecycleScriptEnabled must be resolvable");
    // SAFETY: `EnabledLifecycleScriptDisabledCancelled` is an
    // `[UnmanagedCallersOnly]` method with exactly this signature, takes only
    // plain values, and the shared runtime stays loaded.
    let disabled_cancelled: extern "C" fn(u64) -> i32 = unsafe {
        runtime.get_function_pointer(
            &assembly_dll,
            helper_type,
            "EnabledLifecycleScriptDisabledCancelled",
        )
    }
    .expect("EnabledLifecycleScriptDisabledCancelled must be resolvable");

    reset();
    let gc_handle = create();
    assert_ne!(gc_handle, 0);

    let mut world = World::new();
    insert_dispatcher(&mut world, proxy_dispatcher(runtime, &assembly_dll));
    world.insert_resource(ScriptTypeMap::new());
    world.insert_resource(FieldMapResource::from_entries(woven_field_map_entries(
        &assembly_dll,
    )));

    let entity = world.spawn();
    let type_name = "ScriptTestAssembly.EnabledLifecycleScript";
    let type_id = managed_script_type_id(type_name);
    let callback_mask = CallbackMask(CallbackMask::CB_UPDATE | CallbackMask::CB_ON_DISABLE);
    register_script_type(&mut world, type_id, type_name, callback_mask);
    add_script_slot(
        &mut world,
        entity,
        type_id,
        gc_handle,
        callback_mask,
        false,
        true,
    );
    bind_script_attachments(&mut world, [(entity, type_id)]);
    acacia_script_cs::systems::script_active_transitions(&mut world);

    assert_eq!(disabled_cancelled(gc_handle), 0);
    script_update(&mut world, 0.016);

    let observed = counts();
    assert_eq!(observed as u32, 1, "Update must complete exactly once");
    assert_eq!(observed >> 32, 1, "deferred Disable must run after Update");
    assert_eq!(disabled_cancelled(gc_handle), 1);
    {
        let store = world.resource::<ManagedScriptStore>();
        let entry = store
            .get(entity, type_id)
            .expect("script storage must survive its authored disable");
        assert!(!acacia_scripting_core::managed_component::is_enabled(&world, entity, type_id));
        assert!(!entry.is_lifecycle_active());
    }

    world.set_active(entity, false);
    acacia_script_cs::systems::script_active_transitions(&mut world);
    {
        let _world_guard =
            acacia_script_cs::ffi::world_ptr::enter_world_ptr(&mut world as *mut World)
                .expect("managed setter must enter the world pointer");
        assert_eq!(set_enabled(gc_handle, 1), 0);
    }
    assert_eq!(disabled_cancelled(gc_handle), 1);
    {
        let store = world.resource::<ManagedScriptStore>();
        let entry = store
            .get(entity, type_id)
            .expect("script storage must survive its inactive authored enable");
        assert!(acacia_scripting_core::managed_component::is_enabled(&world, entity, type_id));
        assert!(!entry.is_lifecycle_active());
    }

    world.set_active(entity, true);
    acacia_script_cs::systems::script_active_transitions(&mut world);
    assert_eq!(
        disabled_cancelled(gc_handle),
        0,
        "the real hierarchy Enable control must reset the disable token"
    );

    let _world_guard = acacia_script_cs::ffi::world_ptr::enter_world_ptr(&mut world as *mut World)
        .expect("managed detach must enter the world pointer");
    assert_eq!(
        acacia_script_cs::ffi::script::acacia_script_detach(
            acacia_script_cs::types::FfiEntity::from(entity),
            acacia_script_cs::types::FfiScriptTypeId(type_id.0),
        ),
        acacia_script_cs::StatusCode::Ok
    );
}

#[cfg(feature = "dimension-3d")]
#[test]
fn managed_product_scale_empty_and_field_transform_callbacks() {
    const EMPTY_SCRIPT_COUNT: usize = 64;
    const PLAYER_MOVER_COUNT: usize = 64;

    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";

    // SAFETY: `CreateEmptyUpdateScript` is an `[UnmanagedCallersOnly]` method
    // with exactly this signature, takes only plain values, and the shared
    // runtime stays loaded.
    let create_empty: extern "C" fn() -> u64 = unsafe {
        runtime.get_function_pointer(&assembly_dll, helper_type, "CreateEmptyUpdateScript")
    }
    .expect("CreateEmptyUpdateScript must be resolvable");
    // SAFETY: `ResetEmptyUpdateCount` is an `[UnmanagedCallersOnly]` method
    // with exactly this signature, takes only plain values, and the shared
    // runtime stays loaded.
    let reset_empty: extern "C" fn() = unsafe {
        runtime.get_function_pointer(&assembly_dll, helper_type, "ResetEmptyUpdateCount")
    }
    .expect("ResetEmptyUpdateCount must be resolvable");
    // SAFETY: `GetEmptyUpdateCount` is an `[UnmanagedCallersOnly]` method with
    // exactly this signature, takes only plain values, and the shared runtime
    // stays loaded.
    let get_empty_count: extern "C" fn() -> i32 =
        unsafe { runtime.get_function_pointer(&assembly_dll, helper_type, "GetEmptyUpdateCount") }
            .expect("GetEmptyUpdateCount must be resolvable");
    // SAFETY: `CreatePlayerMover` is an `[UnmanagedCallersOnly]` method with
    // exactly this signature, takes only plain values, and the shared runtime
    // stays loaded.
    let create_mover: extern "C" fn() -> u64 =
        unsafe { runtime.get_function_pointer(&assembly_dll, helper_type, "CreatePlayerMover") }
            .expect("CreatePlayerMover must be resolvable");
    // SAFETY: `FreeTestHandle` is an `[UnmanagedCallersOnly]` method with
    // exactly this signature, takes only plain values, and the shared runtime
    // stays loaded.
    let free: extern "C" fn(u64) =
        unsafe { runtime.get_function_pointer(&assembly_dll, helper_type, "FreeTestHandle") }
            .expect("FreeTestHandle must be resolvable");

    struct ManagedHandles {
        values: Vec<u64>,
        free: extern "C" fn(u64),
    }

    impl Drop for ManagedHandles {
        fn drop(&mut self) {
            for handle in self.values.drain(..) {
                (self.free)(handle);
            }
        }
    }

    reset_empty();
    let mut handles = ManagedHandles {
        values: Vec::with_capacity(EMPTY_SCRIPT_COUNT + PLAYER_MOVER_COUNT),
        free,
    };
    let mut world = World::new();
    insert_dispatcher(&mut world, proxy_dispatcher(runtime, &assembly_dll));
    world.insert_resource(ScriptTypeMap::new());
    world.insert_resource(FieldMapResource::from_entries(woven_field_map_entries(
        &assembly_dll,
    )));
    world.register_component::<LocalTransform3D>("LocalTransform3D");

    let callback_mask = CallbackMask(CallbackMask::CB_UPDATE);
    let empty_type_id = managed_script_type_id("ScriptTestAssembly.EmptyUpdateScript");
    register_script_type(
        &mut world,
        empty_type_id,
        "EmptyUpdateScript",
        callback_mask,
    );
    for _ in 0..EMPTY_SCRIPT_COUNT {
        let handle = create_empty();
        assert_ne!(handle, 0);
        handles.values.push(handle);
        let entity = world.spawn();
        add_script_slot(
            &mut world,
            entity,
            empty_type_id,
            handle,
            callback_mask,
            true,
            true,
        );
    }

    let mover_type_id = managed_script_type_id("ScriptTestAssembly.PlayerMover");
    register_script_type(&mut world, mover_type_id, "PlayerMover", callback_mask);
    world.resource_mut::<ScriptTypeMap>().register_field_blob(
        mover_type_id,
        std::mem::size_of::<f32>(),
        std::mem::align_of::<f32>(),
        std::mem::size_of::<f32>(),
    );

    let speed = 10.0f32;
    let local = LocalTransform3D::identity();
    let mut mover_entities = Vec::with_capacity(PLAYER_MOVER_COUNT);
    for _ in 0..PLAYER_MOVER_COUNT {
        let handle = create_mover();
        assert_ne!(handle, 0);
        handles.values.push(handle);
        let entity = world.spawn();
        let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
        let mut slot = ScriptSlot::new(GCHandle(handle), entity_bits, callback_mask);
        slot.started = 1;
        world.add_component(entity, local);
        world
            .resource_mut::<ManagedScriptStore>()
            .insert(
                entity,
                mover_type_id,
                ManagedScriptEntry::new(slot, speed.to_le_bytes().to_vec()),
                std::mem::size_of::<f32>(),
            )
            .expect("managed product-scale script storage");
        acacia_scripting_core::managed_component::attach(&mut world, entity, mover_type_id, true);
        mover_entities.push(entity);
    }
    bind_script_attachments(
        &mut world,
        mover_entities
            .iter()
            .copied()
            .map(|entity| (entity, mover_type_id)),
    );

    script_update(&mut world, 1.0 / 60.0);

    assert_eq!(
        get_empty_count(),
        i32::try_from(EMPTY_SCRIPT_COUNT).expect("empty callback count")
    );
    let expected_x = speed / 60.0;
    assert!(mover_entities.iter().all(|entity| {
        world
            .get_component::<LocalTransform3D>(*entity)
            .is_some_and(|transform| (transform.position.x - expected_x).abs() < 1e-5)
    }));
}

#[test]
fn managed_aggregate_lifecycle_survives_clone_save_and_fresh_instantiation() {
    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";

    // SAFETY: `CreateAggregateLifecycleScript` is an `[UnmanagedCallersOnly]`
    // method with exactly this signature, takes only plain values, and the
    // shared runtime stays loaded.
    let create: extern "C" fn() -> u64 = unsafe {
        runtime.get_function_pointer(&assembly_dll, helper_type, "CreateAggregateLifecycleScript")
    }
    .expect("CreateAggregateLifecycleScript must be resolvable");
    // SAFETY: `ResetAggregateLifecycleScript` is an `[UnmanagedCallersOnly]`
    // method with exactly this signature, takes only plain values, and the
    // shared runtime stays loaded.
    let reset: extern "C" fn() = unsafe {
        runtime.get_function_pointer(&assembly_dll, helper_type, "ResetAggregateLifecycleScript")
    }
    .expect("ResetAggregateLifecycleScript must be resolvable");
    // SAFETY: `AggregateLifecycleScriptObserved` is an `[UnmanagedCallersOnly]`
    // method with exactly this signature, takes only plain values, and the
    // shared runtime stays loaded.
    let observed: extern "C" fn() -> u64 = unsafe {
        runtime.get_function_pointer(
            &assembly_dll,
            helper_type,
            "AggregateLifecycleScriptObserved",
        )
    }
    .expect("AggregateLifecycleScriptObserved must be resolvable");
    // SAFETY: `AggregateLifecycleTrySubtype` is an `[UnmanagedCallersOnly]`
    // method with exactly this signature, takes only plain values, and the
    // shared runtime stays loaded.
    let try_subtype: extern "C" fn(u64) -> i32 = unsafe {
        runtime.get_function_pointer(&assembly_dll, helper_type, "AggregateLifecycleTrySubtype")
    }
    .expect("AggregateLifecycleTrySubtype must be resolvable");
    // SAFETY: `AggregateLifecycleMutate` is an `[UnmanagedCallersOnly]` method
    // with exactly this signature, takes only plain values, and the shared
    // runtime stays loaded.
    let mutate: extern "C" fn(u64, i32) -> i32 = unsafe {
        runtime.get_function_pointer(&assembly_dll, helper_type, "AggregateLifecycleMutate")
    }
    .expect("AggregateLifecycleMutate must be resolvable");

    let type_name = "ScriptTestAssembly.AggregateLifecycleScript";
    let type_id = managed_script_type_id(type_name);
    let metadata_dir = woven_metadata_dir(&assembly_dll);
    let field_map = acacia_script_fields::field_map::load_named_field_map(&metadata_dir)
        .expect("paired field metadata emitted for the woven fixture must load");
    let field_entry = field_map
        .get_by_id(type_id.value())
        .expect("real Weaver output must contain AggregateLifecycleScript")
        .clone();
    for name in [
        "Settings._baseValue",
        "Settings.Other",
        "Settings.Nested.Counter",
        "Settings.Child.Value",
        "Settings.Box.Value",
        "StructState.Counter",
        "StructState.Nested.Counter",
        "Optional._value",
    ] {
        assert!(
            field_entry.fields.iter().any(|field| field.name == name),
            "fixed aggregate leaf {name} must use its canonical dotted name"
        );
    }
    for name in [
        "Settings.Numbers",
        "Settings.Items",
        "Settings.Lookup",
        "Settings.Seen",
        "PairArray",
        "PairList",
        "PairMap",
        "PairSet",
    ] {
        assert!(
            field_entry
                .dynamic_fields
                .iter()
                .any(|field| field.name == name),
            "dynamic aggregate field {name} must use its canonical name"
        );
    }

    let mask = CallbackMask(
        CallbackMask::CB_AWAKE
            | CallbackMask::CB_START
            | CallbackMask::CB_UPDATE
            | CallbackMask::CB_DESTROY,
    );
    let mut world = World::new();
    insert_dispatcher(&mut world, proxy_dispatcher(runtime, &assembly_dll));
    world.insert_resource(ScriptTypeMap::new());
    insert_script_field_metadata(&mut world, field_map);
    acacia_script_cs::systems::install_script_clone_observer(&mut world);

    let entity = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let source_node_id = world.assign_id(entity);
    let entity_bits = (entity.generation() as u64) << 32 | entity.index() as u64;
    let source_handle = {
        acacia_script_cs::ffi::world_ptr::enter_world(&mut world, |scope| {
            let fingerprint = scope.with_mut(|world| script_layout_fingerprint(world, type_id));
            // SAFETY: `type_name` is the `'static` UTF-8 literal bound at the top of this test, so
            // `name_ptr` and `name_len` (its byte length, positive and far below `i32::MAX`) cover
            // exactly its bytes, as the `# Safety` section of `acacia_script_register_type`
            // requires; the name is copied into the registry before return.
            let register_status = unsafe {
                acacia_script_cs::ffi::script::acacia_script_register_type(
                    acacia_script_cs::types::FfiScriptTypeId(type_id.value()),
                    fingerprint,
                    type_name.as_ptr(),
                    type_name.len() as i32,
                    mask.0,
                )
            };
            assert_eq!(register_status, acacia_script_cs::StatusCode::Ok);
            reset();
            let source_handle = create();
            assert_ne!(source_handle, 0);
            let attach_status = acacia_script_cs::ffi::script::acacia_script_attach(
                acacia_script_cs::types::FfiEntity(entity_bits),
                acacia_script_cs::types::FfiScriptTypeId(type_id.value()),
                acacia_script_cs::types::FfiGCHandle(source_handle),
            );
            assert_eq!(attach_status, acacia_script_cs::StatusCode::Ok);
            assert_eq!(
                observed(),
                0,
                "Awake must run before authored references exist"
            );
            source_handle
        })
        .expect("no world is bound")
    };

    script_update(&mut world, 0.016);
    assert_eq!(
        observed(),
        (1u64 << 14) - 1,
        "initial Start and Update must observe defaults, nested RMW, collection mutations, and private constructor state"
    );

    {
        acacia_script_cs::ffi::world_ptr::enter_world(&mut world, |scope| {
            let before = scope
                .with_mut(|world| script_storage_snapshot(world, entity, type_id, &field_entry));
            assert_eq!(try_subtype(source_handle), 1);
            let after = scope
                .with_mut(|world| script_storage_snapshot(world, entity, type_id, &field_entry));
            assert_eq!(
                after, before,
                "a rejected runtime subtype must not change fixed or dynamic native storage"
            );
        })
        .expect("no world is bound");
    }

    let registry = acacia_node::NodeComponentRegistry::default();
    let saved = acacia_node::save_node(
        &world,
        &registry,
        uuid::Uuid::new_v4(),
        "Aggregate lifecycle",
        &[entity],
    )
    .expect("aggregate lifecycle node must save");
    let saved_toml =
        acacia_node::to_toml_string(&saved).expect("aggregate lifecycle node must serialize");
    let script_table = saved.nodes[0]
        .scripts
        .get(type_name)
        .and_then(|value| value.as_table())
        .expect("saved node must contain the canonical aggregate script table");
    assert_eq!(
        script_table
            .get("Settings.Other")
            .and_then(|value| value.as_integer()),
        Some(99)
    );
    assert_eq!(
        script_table
            .get("StructState.Counter")
            .and_then(|value| value.as_integer()),
        Some(21)
    );
    for name in [
        "Settings.Items",
        "Settings.Lookup",
        "PairArray",
        "PairList",
        "PairMap",
        "PairSet",
    ] {
        assert!(
            script_table.contains_key(name),
            "saved script table must contain {name}"
        );
    }
    assert!(
        saved_toml.contains("\"Settings.Other\" = 99"),
        "serialized node text must preserve dotted keys literally"
    );

    let source_before_clone = script_storage_snapshot(&world, entity, type_id, &field_entry);
    let clone = world
        .clone_entity_recursive(entity, None)
        .expect("aggregate script entity must clone");
    world.assign_id(clone);
    assert_eq!(
        script_storage_snapshot(&world, clone, type_id, &field_entry),
        source_before_clone,
        "clone must begin with an independent deep copy of fixed and dynamic storage"
    );
    let clone_bits = (clone.generation() as u64) << 32 | clone.index() as u64;
    acacia_script_cs::ffi::world_ptr::enter_world(&mut world, |_| {
        let clone_handle = create();
        assert_ne!(clone_handle, 0);
        let attach_status = acacia_script_cs::ffi::script::acacia_script_attach(
            acacia_script_cs::types::FfiEntity(clone_bits),
            acacia_script_cs::types::FfiScriptTypeId(type_id.value()),
            acacia_script_cs::types::FfiGCHandle(clone_handle),
        );
        assert_eq!(attach_status, acacia_script_cs::StatusCode::Ok);
        assert_eq!(mutate(clone_handle, 111), 1);
    })
    .expect("no world is bound");
    assert_eq!(
        script_storage_snapshot(&world, entity, type_id, &field_entry),
        source_before_clone,
        "mutating the clone must not change the source"
    );
    let clone_after_mutation = script_storage_snapshot(&world, clone, type_id, &field_entry);
    assert_ne!(clone_after_mutation, source_before_clone);
    {
        acacia_script_cs::ffi::world_ptr::enter_world(&mut world, |_| {
            assert_eq!(mutate(source_handle, 222), 1);
        })
        .expect("no world is bound");
    }
    assert_eq!(
        script_storage_snapshot(&world, clone, type_id, &field_entry),
        clone_after_mutation,
        "mutating the source must not change the clone"
    );

    {
        acacia_script_cs::ffi::world_ptr::enter_world(&mut world, |_| {
            for bits in [clone_bits, entity_bits] {
                let detach_status = acacia_script_cs::ffi::script::acacia_script_detach(
                    acacia_script_cs::types::FfiEntity(bits),
                    acacia_script_cs::types::FfiScriptTypeId(type_id.value()),
                );
                assert_eq!(detach_status, acacia_script_cs::StatusCode::Ok);
            }
        })
        .expect("no world is bound");
    }
    world.despawn(clone);

    let mut loaded_world = World::new();
    insert_dispatcher(&mut loaded_world, proxy_dispatcher(runtime, &assembly_dll));
    loaded_world.insert_resource(ScriptTypeMap::new());
    insert_script_field_metadata(
        &mut loaded_world,
        acacia_script_fields::field_map::load_named_field_map(&metadata_dir)
            .expect("paired field metadata must reload for the fresh world"),
    );
    acacia_node::register_node_runtime_components(&mut loaded_world);
    {
        acacia_script_cs::ffi::world_ptr::enter_world(&mut loaded_world, |scope| {
            let fingerprint = scope.with_mut(|world| script_layout_fingerprint(world, type_id));
            // SAFETY: The same `'static` UTF-8 literal `type_name` is registered again for the
            // fresh `loaded_world`: `name_ptr` and `name_len` (its positive byte length, far below
            // `i32::MAX`) cover exactly its bytes, which meets the `# Safety` section of
            // `acacia_script_register_type`.
            let register_status = unsafe {
                acacia_script_cs::ffi::script::acacia_script_register_type(
                    acacia_script_cs::types::FfiScriptTypeId(type_id.value()),
                    fingerprint,
                    type_name.as_ptr(),
                    type_name.len() as i32,
                    mask.0,
                )
            };
            assert_eq!(register_status, acacia_script_cs::StatusCode::Ok);
        })
        .expect("no world is bound");
    }
    let loaded = acacia_node::instantiate_node_file(&mut loaded_world, &registry, &saved, None)
        .expect("saved aggregate lifecycle node must instantiate with fresh node IDs");
    acacia_node::mark_node_entities(&mut loaded_world, &loaded.all_entities);
    let loaded_entity = loaded.root_entities[0];
    assert_ne!(
        loaded_world
            .get_entity_id(loaded_entity)
            .expect("instantiated root must have a node ID"),
        source_node_id
    );
    let loaded_bits = (loaded_entity.generation() as u64) << 32 | loaded_entity.index() as u64;
    {
        acacia_script_cs::ffi::world_ptr::enter_world(&mut loaded_world, |_| {
            reset();
            let loaded_handle = create();
            assert_ne!(loaded_handle, 0);
            let attach_status = acacia_script_cs::ffi::script::acacia_script_attach(
                acacia_script_cs::types::FfiEntity(loaded_bits),
                acacia_script_cs::types::FfiScriptTypeId(type_id.value()),
                acacia_script_cs::types::FfiGCHandle(loaded_handle),
            );
            assert_eq!(attach_status, acacia_script_cs::StatusCode::Ok);
            assert_eq!(
                observed(),
                1u64 << 21,
                "Awake must observe every aggregate Node reference after fresh-ID remapping and before Start"
            );
        })
        .expect("no world is bound");
    }

    script_update(&mut loaded_world, 0.016);
    assert_eq!(
        observed(),
        (1u64 << 22) - (1u64 << 6),
        "fresh instantiation must preserve aggregate state and then run Awake, Start, and Update in order"
    );
    {
        acacia_script_cs::ffi::world_ptr::enter_world(&mut loaded_world, |_| {
            let detach_status = acacia_script_cs::ffi::script::acacia_script_detach(
                acacia_script_cs::types::FfiEntity(loaded_bits),
                acacia_script_cs::types::FfiScriptTypeId(type_id.value()),
            );
            assert_eq!(detach_status, acacia_script_cs::StatusCode::Ok);
        })
        .expect("no world is bound");
    }
}

#[cfg(all(feature = "acacia-physics3d", feature = "test-support"))]
use acacia_physics3d_ffi::test_support::Rigidbody3D;

/// Without the physics package the physics crate is not linked, and the world
/// still holds a native component under the rigidbody's name that scripts must
/// not resolve. It has braces so the test builds it with `default()` like the
/// real component.
#[cfg(not(feature = "acacia-physics3d"))]
#[derive(Clone, Copy, Default, acacia_ecs::Component)]
#[component(enableable)]
struct Rigidbody3D {}

#[cfg(any(not(feature = "acacia-physics3d"), feature = "test-support"))]
#[test]
fn end_to_end_component_lookup_is_unified_for_scripts_and_native_components() {
    let (assembly_dll, _) = build_and_get_paths();

    let _serial = serial();
    let runtime = shared_host().runtime();

    let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";

    // SAFETY: `ResetLookupProbe` is an `[UnmanagedCallersOnly]` method with
    // exactly this signature, takes only plain values, and the shared runtime
    // stays loaded.
    let reset_fn: extern "C" fn() =
        unsafe { runtime.get_function_pointer(&assembly_dll, helper_type, "ResetLookupProbe") }
            .expect("ResetLookupProbe must be resolvable");

    // SAFETY: `GetLookupProbeFlags` is an `[UnmanagedCallersOnly]` method with
    // exactly this signature, takes only plain values, and the shared runtime
    // stays loaded.
    let get_flags_fn: extern "C" fn() -> i32 =
        unsafe { runtime.get_function_pointer(&assembly_dll, helper_type, "GetLookupProbeFlags") }
            .expect("GetLookupProbeFlags must be resolvable");

    // SAFETY: `CreateLookupTarget` is an `[UnmanagedCallersOnly]` method with
    // exactly this signature, takes only plain values, and the shared runtime
    // stays loaded.
    let create_target_fn: extern "C" fn() -> u64 =
        unsafe { runtime.get_function_pointer(&assembly_dll, helper_type, "CreateLookupTarget") }
            .expect("CreateLookupTarget must be resolvable");

    // SAFETY: `CreateLookupProbe` is an `[UnmanagedCallersOnly]` method with
    // exactly this signature, takes only plain values, and the shared runtime
    // stays loaded.
    let create_probe_fn: extern "C" fn() -> u64 =
        unsafe { runtime.get_function_pointer(&assembly_dll, helper_type, "CreateLookupProbe") }
            .expect("CreateLookupProbe must be resolvable");

    let dispatcher = proxy_dispatcher(runtime, &assembly_dll);

    reset_fn();

    let mut world = World::new();
    insert_dispatcher(&mut world, dispatcher);
    world.insert_resource(ScriptTypeMap::new());
    world.register_component::<Rigidbody3D>("Rigidbody3D");

    let entity = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    world.insert(entity, Rigidbody3D::default());

    let target_handle = create_target_fn();
    let probe_handle = create_probe_fn();
    assert_ne!(target_handle, 0);
    assert_ne!(probe_handle, 0);

    let target_type = ScriptTypeId::from_raw_unchecked(120);
    let probe_type = ScriptTypeId::from_raw_unchecked(121);
    register_script_type(&mut world, target_type, "LookupTarget", CallbackMask::ALL);
    register_script_type(&mut world, probe_type, "LookupProbe", CallbackMask::ALL);
    world
        .resource_mut::<ScriptTypeMap>()
        .set_execution_order(target_type, -10);
    world
        .resource_mut::<ScriptTypeMap>()
        .set_execution_order(probe_type, 10);

    add_script_slot(
        &mut world,
        entity,
        target_type,
        target_handle,
        CallbackMask::ALL,
        false,
        true,
    );
    add_script_slot(
        &mut world,
        entity,
        probe_type,
        probe_handle,
        CallbackMask::ALL,
        false,
        true,
    );

    script_update(&mut world, 0.016);

    let flags = get_flags_fn();
    let expected_component_flags = 0b0010_1111
        | if cfg!(feature = "acacia-physics3d") {
            0b0100_0000
        } else {
            0
        };
    assert_eq!(
        flags & 0b0110_1111,
        expected_component_flags,
        "LookupProbe must resolve sibling scripts, and native Rigidbody only when acacia-physics3d is enabled; flags={flags:#010b}"
    );
    assert_eq!(
        flags & 0b0001_0000,
        0,
        "Require<LookupTarget>() must not throw; flags={flags:#010b}"
    );
}

/// Run a PlayerMover script for 60 frames and verify X position advances.
///
/// PlayerMover.Update() moves the entity along X by Speed * Time.DeltaTime.
/// After 60 frames at 1/60 s and speed 10, X should be ~10.0.
#[cfg(feature = "dimension-3d")]
#[test]
fn player_mover_60_frames() {
    let (assembly_dll, _) = build_and_get_paths();

    let _serial = serial();
    let runtime = shared_host().runtime();

    let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";
    let delta_time: f32 = 1.0 / 60.0;
    let frames: u32 = 60;

    // SAFETY: `CreatePlayerMover` is an `[UnmanagedCallersOnly]` method with
    // exactly this signature, takes only plain values, and the shared runtime
    // stays loaded.
    let create_fn: extern "C" fn() -> u64 =
        unsafe { runtime.get_function_pointer(&assembly_dll, helper_type, "CreatePlayerMover") }
            .expect("CreatePlayerMover must be resolvable");

    let dispatcher = proxy_dispatcher(runtime, &assembly_dll);

    let speed: f32 = 10.0;
    let gc_handle_value = create_fn();
    assert_ne!(
        gc_handle_value, 0,
        "CreatePlayerMover must return a non-zero GCHandle"
    );

    let mut world = World::new();
    insert_dispatcher(&mut world, dispatcher);
    world.insert_resource(ScriptTypeMap::new());
    world.insert_resource(FieldMapResource::from_entries(woven_field_map_entries(
        &assembly_dll,
    )));

    let entity = world.spawn();
    add_transform_3d(&mut world, entity);
    // Speed is a woven Tier-1 field: the managed getter resolves the blob by
    // the REAL managed type id, and the harness seeds it like the TOML→blob
    // loader would.
    let tid = managed_script_type_id("ScriptTestAssembly.PlayerMover");
    register_script_type(&mut world, tid, "PlayerMover", CallbackMask::ALL);
    add_script_slot(
        &mut world,
        entity,
        tid,
        gc_handle_value,
        CallbackMask::ALL,
        false,
        true,
    );
    add_script_field_blob(&mut world, entity, tid, &speed.to_le_bytes(), 4);

    for _ in 0..frames {
        script_update(&mut world, delta_time);
    }

    // Read the position back from the world: proves the woven Speed getter
    // pulled the blob-seeded 10.0 inside Update on every frame.
    let actual_x = world
        .get_component::<Transform3D>(entity)
        .expect("PlayerMover entity must keep its transform")
        .position
        .x;
    assert!(
        actual_x > 9.5 && actual_x < 10.5,
        "expected X ~ 10.0 after 60 frames at blob-seeded speed 10, got {:.4}",
        actual_x,
    );
}

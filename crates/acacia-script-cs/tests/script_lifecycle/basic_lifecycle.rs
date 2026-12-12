#[test]
fn managed_runtime_init_succeeds() {
    let (_serial, _world) = setup_world_with_managed_dispatcher();
}

#[test]
fn assets_load_data_ref_loads_baked_acaciadata_from_runtime_catalog() {
    use acacia_script_cs::data_dispatch::{DataDispatcher, DataLoadFn};
    use acacia_script_cs::ffi::world_ptr::enter_world;

    struct AssetCacheGuard {
        root: std::path::PathBuf,
    }

    impl Drop for AssetCacheGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    let (assembly_dll, _) = build_and_get_paths();

    let _serial = serial();
    let runtime = shared_host().runtime();

    let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";

    // SAFETY: `ProxyDataLoad` is an `[UnmanagedCallersOnly]` method with
    // exactly this signature and the shared runtime stays loaded.
    let data_load_fn: DataLoadFn =
        unsafe { runtime.get_function_pointer(&assembly_dll, helper_type, "ProxyDataLoad") }
            .expect("ProxyDataLoad must be resolvable");

    // SAFETY: `LoadTestStatsAsset` is an `[UnmanagedCallersOnly]` method with
    // exactly this signature and the shared runtime stays loaded.
    let load_asset_fn: unsafe extern "C" fn(*const u8) -> i32 =
        unsafe { runtime.get_function_pointer(&assembly_dll, helper_type, "LoadTestStatsAsset") }
            .expect("LoadTestStatsAsset must be resolvable");

    let asset_id = acacia_core::AssetId::new();
    let root = std::env::temp_dir().join(format!("acacia-data-e2e-{asset_id}"));
    let cache_file = "test_stats.acaciadata";
    let data_path = root.join(cache_file);
    let _guard = AssetCacheGuard { root: root.clone() };

    std::fs::create_dir_all(&root).expect("data asset cache directory must be created");
    let value = acacia_binary::Value::Table(
        [
            ("Damage".to_string(), acacia_binary::Value::Float(25.5)),
            ("Level".to_string(), acacia_binary::Value::Integer(7)),
            (
                "Name".to_string(),
                acacia_binary::Value::String("Sword".to_string()),
            ),
            (
                "type".to_string(),
                acacia_binary::Value::String("TestStats".to_string()),
            ),
        ]
        .into_iter()
        .collect(),
    );
    std::fs::write(&data_path, acacia_binary::binary_value::encode(&value).unwrap())
        .expect("baked data asset fixture must be written");

    let mut catalog = acacia_loader::DevelopmentCatalog::new();
    catalog.register(asset_id, "TestStats", cache_file, None);
    let mut server = acacia_loader::AssetServer::new();
    server.add_catalog(catalog);
    server.add_provider(acacia_loader::DevelopmentProvider::new(&root));

    let mut world = World::new();
    world.insert_resource(server);
    world.insert_resource(DataDispatcher {
        load: Some(data_load_fn),
        evict: None,
        reload: None,
    });

    enter_world(&mut world, |_| {
        // SAFETY: `load_asset_fn` is `TestHelper.LoadTestStatsAsset`, resolved above with its exact
        // native signature from the static shared runtime. Its one pointer is the 16 big-endian
        // UUID bytes of `asset_id`, a temporary that lives until the call returns and that the
        // helper only reads, and `enter_world` binds the world the managed asset load goes through.
        let result = unsafe { load_asset_fn(asset_id.uuid().as_bytes().as_ptr()) };

        assert_eq!(
            result, 0,
            "Assets.Load<TestStats>(AssetRef<TestStats>) must load the .acaciadata through the asset database path"
        );
    })
    .expect("no world is bound");
}

#[test]
fn serialized_asset_ref_nodeasset_loads_and_instantiates() {
    use acacia_core::AssetState;
    use acacia_loader::AssetServer;
    use acacia_script_cs::ffi::world_ptr::{cross_world, enter_world};
    use acacia_scripting_core::script_commands::DeferredWorldScope;

    let (assembly_dll, _) = build_and_get_paths();

    let _serial = serial();
    let runtime = shared_host().runtime();
    initialize_test_serialization(runtime, &assembly_dll);

    let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";
    // SAFETY: `LoadSerializedNodeAssetAndSpawn` is an `[UnmanagedCallersOnly]`
    // method with exactly this signature and the shared runtime stays loaded.
    let load_asset_fn: unsafe extern "C" fn(u64, *const u8) -> i32 = unsafe {
        runtime.get_function_pointer(
            &assembly_dll,
            helper_type,
            "LoadSerializedNodeAssetAndSpawn",
        )
    }
    .expect("LoadSerializedNodeAssetAndSpawn must be resolvable");
    // SAFETY: `CreateSerializedNodeSpawner` is an `[UnmanagedCallersOnly]`
    // method with exactly this signature, takes only plain values, and the
    // shared runtime stays loaded.
    let create: extern "C" fn() -> u64 = unsafe {
        runtime.get_function_pointer(&assembly_dll, helper_type, "CreateSerializedNodeSpawner")
    }
    .expect("CreateSerializedNodeSpawner must be resolvable");

    let asset_id = acacia_core::AssetId::new();
    let tree_id = uuid::Uuid::new_v4();
    let node_id = uuid::Uuid::new_v4();
    let toml = format!(
        r#"[node_file]
id = "{tree_id}"
name = "Serialized Prefab"
format_version = {NODE_FORMAT}

[[node]]
id = "{node_id}"
name = "Root"
dimension = "general"
"#
    );

    let mut world = World::new();
    insert_dispatcher(&mut world, proxy_dispatcher(runtime, &assembly_dll));
    world.insert_resource(ScriptTypeMap::new());
    world.insert_resource(FieldMapResource::from_entries(woven_field_map_entries(
        &assembly_dll,
    )));
    acacia_node::register_node_runtime_components(&mut world);
    world.insert_resource(acacia_node::NodeComponentRegistry::default());

    let node_file = acacia_node::parse_node_file(&toml)
        .expect("authored node fixture must satisfy the source schema");
    let packed = acacia_node::binary::write_binary(&node_file)
        .expect("authored node fixture must bake into the runtime format");
    let mut server = AssetServer::new();
    server.register_loader(acacia_node::NodeAssetLoader);
    let handle = server.load_from_bytes::<acacia_node::NodeAsset>(asset_id, &packed);
    assert_eq!(handle.state(), AssetState::Loaded);
    world.insert_resource(server);

    enter_world(&mut world, |scope| {
        let type_name = "ScriptTestAssembly.SerializedNodeSpawner";
        let type_id = managed_script_type_id(type_name);
        let mask = CallbackMask::NONE;
        let fingerprint = scope.with_mut(|world| script_layout_fingerprint(world, type_id));
        // SAFETY: `type_name` is a `'static` UTF-8 literal two lines up, so `name_ptr` and
        // `name_len` (its positive byte length, far below `i32::MAX`) cover exactly its bytes, as
        // the `# Safety` section of `acacia_script_register_type` requires.
        let register_status = unsafe {
            acacia_script_cs::ffi::script::acacia_script_register_type(
                acacia_script_cs::types::FfiScriptTypeId(type_id.0),
                fingerprint,
                type_name.as_ptr(),
                type_name.len() as i32,
                mask.0,
            )
        };
        assert_eq!(register_status, acacia_script_cs::StatusCode::Ok);
        let entity = scope.with_mut(|world| world.spawn());
        let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
        let gc_handle = create();
        let attach_status = acacia_script_cs::ffi::script::acacia_script_attach(
            acacia_script_cs::types::FfiEntity(entity_bits),
            acacia_script_cs::types::FfiScriptTypeId(type_id.0),
            acacia_script_cs::types::FfiGCHandle(gc_handle),
        );
        assert_eq!(attach_status, acacia_script_cs::StatusCode::Ok);
        // SAFETY: `load_asset_fn` is `TestHelper.LoadSerializedNodeAssetAndSpawn` with its exact
        // native signature from the static shared runtime. `gc_handle` is the plain handle value of
        // the spawner attached just above, and the pointer is the 16 big-endian UUID bytes of
        // `asset_id`, a temporary the helper only reads before it returns.
        let result = unsafe { load_asset_fn(gc_handle, asset_id.uuid().as_bytes().as_ptr()) };
        assert_eq!(result, 0);
        let alive = scope.with_mut(|world| world.alive_count());
        scope.with_mut(|world| {
            let mut deferred = DeferredWorldScope::enter(world);
            // SAFETY: Same call inside a deferred scope that is dropped uncommitted: `gc_handle` is
            // still the attached spawner, the UUID pointer covers `asset_id`'s 16 bytes until the
            // call returns, and `cross_world` lends `deferred.world()` to the managed spawn.
            let status = cross_world(deferred.world(), || unsafe {
                load_asset_fn(gc_handle, asset_id.uuid().as_bytes().as_ptr())
            });
            assert_eq!(status, 0);
        });
        scope.with_mut(|world| {
            assert_eq!(
                world.alive_count(),
                alive,
                "aborted CLR spawn must release its reservation"
            );
        });
        scope.with_mut(|world| {
            let mut deferred = DeferredWorldScope::enter(world);
            // SAFETY: Same call again, in a deferred scope that commits afterwards: `gc_handle` is
            // still attached, the UUID pointer covers `asset_id`'s 16 bytes for the whole call, and
            // `cross_world` lends `deferred.world()` to the managed spawn.
            let status = cross_world(deferred.world(), || unsafe {
                load_asset_fn(gc_handle, asset_id.uuid().as_bytes().as_ptr())
            });
            assert_eq!(status, 0);
            deferred.commit();
        });
        scope.with_mut(|world| {
            assert_eq!(
                acacia_scripting_core::script_commands::flush_core_commands(world),
                acacia_script_cs::StatusCode::Ok
            );
        });
        scope.with_mut(|world| {
            assert_eq!(
                world.alive_count(),
                alive + 1,
                "committed CLR spawn must materialize once"
            );
        });
        let detach_status = acacia_script_cs::ffi::script::acacia_script_detach(
            acacia_script_cs::types::FfiEntity(entity_bits),
            acacia_script_cs::types::FfiScriptTypeId(type_id.0),
        );
        assert_eq!(detach_status, acacia_script_cs::StatusCode::Ok);

        assert_eq!(
            result, 0,
            "[SerializeField] AssetRef<NodeAsset> woven into the field blob must round-trip through the reference accessors, load through Assets.Load, and instantiate"
        );
    })
    .expect("no world is bound");
}

#[test]
fn start_called_once_across_frames() {
    let (assembly_dll, _) = build_and_get_paths();
    let (_serial, mut world) = setup_world_with_fixture_dispatcher(&assembly_dll);
    let handle = create_start_counter_handle(&assembly_dll);
    let entity = world.spawn();
    let tid = ScriptTypeId(1);
    register_script_type(&mut world, tid, "Test", CallbackMask::ALL);
    add_script_slot(
        &mut world,
        entity,
        tid,
        handle,
        CallbackMask::ALL,
        false,
        true,
    );

    script_update(&mut world, 0.016);
    script_update(&mut world, 0.016);

    assert!(
        is_script_started(&mut world, entity, tid),
        "script must be marked started after first update"
    );
}

#[test]
fn disabled_script_skips_start_and_update() {
    let (_serial, mut world) = setup_world_with_managed_dispatcher();
    let entity = world.spawn();
    let tid = ScriptTypeId(2);
    register_script_type(&mut world, tid, "Test", CallbackMask::ALL);
    add_script_slot(&mut world, entity, tid, 0, CallbackMask::ALL, false, false);

    script_update(&mut world, 0.016);

    assert!(
        !is_script_started(&mut world, entity, tid),
        "disabled script must not be started"
    );
}

#[test]
fn multiple_scripts_per_entity_all_started() {
    let (assembly_dll, _) = build_and_get_paths();
    let (_serial, mut world) = setup_world_with_fixture_dispatcher(&assembly_dll);
    let handle1 = create_start_counter_handle(&assembly_dll);
    let handle2 = create_start_counter_handle(&assembly_dll);
    let entity = world.spawn();
    let tid1 = ScriptTypeId(3);
    let tid2 = ScriptTypeId(4);
    register_script_type(&mut world, tid1, "TestA", CallbackMask::ALL);
    register_script_type(&mut world, tid2, "TestB", CallbackMask::ALL);
    add_script_slot(
        &mut world,
        entity,
        tid1,
        handle1,
        CallbackMask::ALL,
        false,
        true,
    );
    add_script_slot(
        &mut world,
        entity,
        tid2,
        handle2,
        CallbackMask::ALL,
        false,
        true,
    );

    script_update(&mut world, 0.016);

    assert!(
        is_script_started(&mut world, entity, tid1),
        "first script must be marked started"
    );
    assert!(
        is_script_started(&mut world, entity, tid2),
        "second script must be marked started"
    );
}

#[test]
fn despawn_removes_scripts() {
    let (_serial, mut world) = setup_world_with_managed_dispatcher();
    let entity = world.spawn();
    let tid = ScriptTypeId(5);
    register_script_type(&mut world, tid, "Test", CallbackMask::ALL);
    add_script_slot(&mut world, entity, tid, 0, CallbackMask::ALL, false, true);
    assert!(has_script(&world, entity, tid));

    world.despawn(entity);
    assert!(
        !has_script(&world, entity, tid),
        "managed script entry must be removed after despawn"
    );
}

#[test]
fn already_started_script_skips_on_start() {
    let (_serial, mut world) = setup_world_with_managed_dispatcher();
    let entity = world.spawn();
    let tid = ScriptTypeId(6);
    register_script_type(&mut world, tid, "Test", CallbackMask::ALL);
    add_script_slot(&mut world, entity, tid, 0, CallbackMask::ALL, true, true);

    script_update(&mut world, 0.016);

    assert!(
        is_script_started(&mut world, entity, tid),
        "previously-started script must still be started"
    );
}

#[test]
fn multiple_entities_all_get_started() {
    let (assembly_dll, _) = build_and_get_paths();
    let (_serial, mut world) = setup_world_with_fixture_dispatcher(&assembly_dll);
    let h1 = create_start_counter_handle(&assembly_dll);
    let h2 = create_start_counter_handle(&assembly_dll);
    let h3 = create_start_counter_handle(&assembly_dll);
    let e1 = world.spawn();
    let e2 = world.spawn();
    let e3 = world.spawn();
    let tid1 = ScriptTypeId(10);
    let tid2 = ScriptTypeId(11);
    let tid3 = ScriptTypeId(12);
    register_script_type(&mut world, tid1, "A", CallbackMask::ALL);
    register_script_type(&mut world, tid2, "B", CallbackMask::ALL);
    register_script_type(&mut world, tid3, "C", CallbackMask::ALL);
    add_script_slot(&mut world, e1, tid1, h1, CallbackMask::ALL, false, true);
    add_script_slot(&mut world, e2, tid2, h2, CallbackMask::ALL, false, true);
    add_script_slot(&mut world, e3, tid3, h3, CallbackMask::ALL, false, true);

    script_update(&mut world, 0.016);

    assert!(is_script_started(&mut world, e1, tid1));
    assert!(is_script_started(&mut world, e2, tid2));
    assert!(is_script_started(&mut world, e3, tid3));
}

/// End-to-end test: a real managed GCHandle is created by calling into
/// ScriptTestAssembly's TestHelper.CreateStartCounter, and the lifecycle
/// dispatch is wired using proxy callbacks that live in the SAME
/// assembly-load context as the script objects.
///
/// Background: `load_assembly_and_get_function_pointer` loads each assembly
/// into an isolated AssemblyLoadContext. GCHandle.Target objects created in
/// one context appear as a different type to code from another context, causing
/// `as AcaciaScript` casts in ScriptBridge to return null. The proxy methods
/// in TestHelper replicate the ScriptBridge logic entirely within ScriptTestAssembly's
/// context, so type identity is preserved end-to-end.
#[test]
fn end_to_end_start_counter_with_real_gc_handle() {
    let (assembly_dll, _) = build_and_get_paths();

    let _serial = serial();
    let runtime = shared_host().runtime();

    let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";

    // SAFETY: `ProxyOnStart` is an `[UnmanagedCallersOnly]` method with exactly
    // this signature and the shared runtime stays loaded.
    let on_start: unsafe extern "C" fn(u64, u64) =
        unsafe { runtime.get_function_pointer(&assembly_dll, helper_type, "ProxyOnStart") }
            .expect("ProxyOnStart must be resolvable");

    let dispatcher = proxy_dispatcher(runtime, &assembly_dll);

    // SAFETY: `ResetStartCount` is an `[UnmanagedCallersOnly]` method with
    // exactly this signature, takes only plain values, and the shared runtime
    // stays loaded.
    let reset_fn: extern "C" fn() =
        unsafe { runtime.get_function_pointer(&assembly_dll, helper_type, "ResetStartCount") }
            .expect("ResetStartCount must be resolvable");

    // SAFETY: `CreateStartCounter` is an `[UnmanagedCallersOnly]` method with
    // exactly this signature, takes only plain values, and the shared runtime
    // stays loaded.
    let create_fn: extern "C" fn() -> u64 =
        unsafe { runtime.get_function_pointer(&assembly_dll, helper_type, "CreateStartCounter") }
            .expect("CreateStartCounter must be resolvable");

    // SAFETY: `GetStartCount` is an `[UnmanagedCallersOnly]` method with
    // exactly this signature, takes only plain values, and the shared runtime
    // stays loaded.
    let get_count_fn: extern "C" fn() -> i32 =
        unsafe { runtime.get_function_pointer(&assembly_dll, helper_type, "GetStartCount") }
            .expect("GetStartCount must be resolvable");

    reset_fn();
    assert_eq!(get_count_fn(), 0, "start count must be 0 after reset");

    let gc_handle_value = create_fn();
    assert_ne!(
        gc_handle_value, 0,
        "CreateStartCounter must return a non-zero GCHandle"
    );
    assert_eq!(
        get_count_fn(),
        0,
        "create does not call Start; count must still be 0"
    );

    // SAFETY: `on_start` is `TestHelper.ProxyOnStart`, resolved above with its exact native
    // signature from the static shared runtime. Both arguments are plain values (the non-zero
    // `CreateStartCounter` handle asserted above and entity bits 0); the helper only looks the
    // handle up and bumps a managed counter, so no world needs to be bound.
    unsafe { on_start(gc_handle_value, 0) };
    assert_eq!(
        get_count_fn(),
        1,
        "ProxyOnStart must invoke Start() and increment StartCount"
    );

    reset_fn();

    let mut world = World::new();
    insert_dispatcher(&mut world, dispatcher);
    world.insert_resource(ScriptTypeMap::new());

    let entity = world.spawn();
    let gc_handle_value2 = create_fn();
    let tid = ScriptTypeId(99);
    register_script_type(&mut world, tid, "StartCounter", CallbackMask::ALL);
    add_script_slot(
        &mut world,
        entity,
        tid,
        gc_handle_value2,
        CallbackMask::ALL,
        false,
        true,
    );

    assert_eq!(
        get_count_fn(),
        0,
        "start count must be 0 before any script_update"
    );

    script_update(&mut world, 0.016);

    assert_eq!(
        get_count_fn(),
        1,
        "start count must be 1 after first script_update"
    );

    script_update(&mut world, 0.016);

    assert_eq!(
        get_count_fn(),
        1,
        "start count must remain 1 after second script_update (OnStart fires only once)"
    );

    assert!(is_script_started(&mut world, entity, tid));
}

#[test]
fn managed_clock_table_keeps_application_is_playing_at_zero_scale() {
    use acacia_script_cs::dispatch::ManagedPlayBeginExitFn;
    use acacia_script_cs::ffi::world_ptr::enter_world;

    struct PlayExitGuard(ManagedPlayBeginExitFn);
    impl Drop for PlayExitGuard {
        fn drop(&mut self) {
            assert_eq!((self.0)(), 0, "PlayModeRuntime.BeginExit failed");
        }
    }

    let (assembly_dll, _) = build_and_get_paths();
    let _serial = serial();
    let runtime = shared_host().runtime();
    let (_, _, play) = shared_host()
        .resolve_project_dispatchers(&assembly_dll, "ScriptTestAssembly")
        .expect("project PlayModeRuntime dispatcher must resolve");

    let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";
    // SAFETY: `VerifyClockTablePhase1` and `VerifyClockTablePhase2` are
    // `[UnmanagedCallersOnly]` methods matching `extern "C" fn() -> i32`,
    // and the shared CoreCLR host remains loaded for the process lifetime.
    let phase1: extern "C" fn() -> i32 =
        unsafe { runtime.get_function_pointer(&assembly_dll, helper_type, "VerifyClockTablePhase1") }
            .expect("VerifyClockTablePhase1 must resolve");
    // SAFETY: Same lifetime and exact signature guarantee as `phase1`.
    let phase2: extern "C" fn() -> i32 =
        unsafe { runtime.get_function_pointer(&assembly_dll, helper_type, "VerifyClockTablePhase2") }
            .expect("VerifyClockTablePhase2 must resolve");

    assert_eq!(
        (play.begin_generation)(),
        0,
        "PlayModeRuntime.BeginGeneration must activate managed play"
    );
    let _exit_guard = PlayExitGuard(play.begin_exit);

    let mut world = World::new();
    world.insert_resource(acacia_app::AppExit::default());
    world.insert_resource(acacia_app::Time::new());
    enter_world(&mut world, |_| {
        assert_eq!(phase1(), 0, "phase 1 managed clock checks must pass");
    })
    .expect("no world should already be bound");

    world
        .resource_mut::<acacia_app::Time>()
        .advance_seconds_before_schedule(0.25);

    enter_world(&mut world, |_| {
        assert_eq!(phase2(), 0, "phase 2 managed clock checks must pass");
    })
    .expect("no world should already be bound");
}

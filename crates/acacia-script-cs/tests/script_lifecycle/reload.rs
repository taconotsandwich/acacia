/// Full ALC hot-reload cycle.
///
/// Exercises the full serialize -> unload -> reload -> deserialize path
/// using mock callbacks. Verifies that `full_reload` completes without
/// error and that `re_resolve_callbacks` returns fresh function pointers.
#[test]
fn hot_reload_alc() {
    use acacia_script_cs::hosting::reload::{ReloadCallbacks, full_reload, re_resolve_callbacks};

    let (assembly_dll, _) = build_and_get_paths();
    let engine_dll = engine_dll_path();

    let _serial = serial();
    let runtime = shared_host().runtime();
    initialize_test_serialization(runtime, &assembly_dll);

    let callbacks = ReloadCallbacks::resolve(runtime, &engine_dll)
        .expect("ReloadCallbacks must resolve from engine DLL");

    let result = full_reload(&callbacks);
    assert!(result.is_ok(), "full_reload must succeed: {:?}", result);

    let fresh = re_resolve_callbacks(runtime, &engine_dll);
    assert!(
        fresh.is_ok(),
        "re_resolve_callbacks must succeed after reload"
    );
}

/// A player never reloads, so the game assembly it starts through
/// `initialize_project_assembly` comes from its file, and `Assembly.Location`
/// names that file to the game's code. In the editor's Play it is empty.
#[test]
fn a_player_loads_the_game_assembly_from_its_file() {
    // A player's folder holds the build and the metadata paired with it.
    let (built_dll, _) = build_and_get_paths();
    let scripts = tempfile::tempdir().expect("scripts folder");
    for folder in [staged_paths().output_dir.clone(), woven_metadata_dir(&built_dll)] {
        for entry in std::fs::read_dir(folder).expect("read built scripts") {
            let file = entry.expect("read built scripts").path();
            if file.is_file() {
                std::fs::copy(&file, scripts.path().join(file.file_name().expect("file name")))
                    .expect("install script file");
            }
        }
    }
    let assembly_dll = scripts.path().join("ScriptTestAssembly.dll");
    let (_serial, mut world) = setup_world_with_managed_dispatcher();

    acacia_script_cs::ffi::world_ptr::enter_world(&mut world, |_| {
        shared_host().initialize_project_assembly(&assembly_dll)
    })
    .expect("no world is bound")
    .expect("start the game assembly as a player does");

    // SAFETY: `IsLoadedFromItsFile` is an `[UnmanagedCallersOnly]` method with
    // exactly this signature, and the shared runtime stays loaded.
    let is_loaded_from_its_file: extern "C" fn() -> i32 = unsafe {
        shared_host().runtime().get_function_pointer(
            &assembly_dll,
            "ScriptTestAssembly.TestHelper, ScriptTestAssembly",
            "IsLoadedFromItsFile",
        )
    }
    .expect("IsLoadedFromItsFile");
    assert_eq!(is_loaded_from_its_file(), 1);
}

/// NativeAOT parity: build with NativeAOT, load, initialize, and verify
/// the resulting ScriptDispatcher has all expected callbacks populated.
///
/// This test remains `#[ignore]` because NativeAOT publish is slow (~30s+)
/// and requires the full .NET SDK with AOT workload installed.
#[test]
#[ignore = "publishes an engine NativeAOT library end-to-end (dotnet + ILC); run through the \
            acacia-script-cs NativeAOT parity breadth step"]
fn nativeaot_parity_scenario() {
    use acacia_script_cs::hosting::nativeaot::NativeAotRuntime;
    use acacia_scripting_build::NativeAotBuilder;

    retain_managed_pinvoke_exports();
    let _ = build_and_get_paths();
    let field_map_dir =
        emit_woven_metadata_for_assemblies(&engine_dll_path(), "nativeaot-parity-field-map", false);
    let field_map_path = field_map_dir.join("field_map.bin");
    assert!(field_map_path.is_file(), "Weaver must emit field_map.bin");
    assert!(
        field_map_dir.join("behavior_manifest.json").is_file(),
        "Weaver must emit the paired behavior manifest"
    );
    let _serial = serial();

    let engine_project = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("dotnet")
        .join("Acacia")
        .join("Engine")
        .join("Acacia.Engine.csproj");

    let workspace = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let builder = NativeAotBuilder::new(&engine_project, &workspace.join("target"), "");
    let lib_path = builder.build().expect("NativeAOT build must succeed");

    let nativeaot_runtime = NativeAotRuntime::load(&lib_path).expect("NativeAOT library must load");
    let mut world = World::new();
    world.insert_resource(ScriptTypeMap::new());
    let (data_dispatcher, dispatcher) =
        acacia_script_cs::ffi::world_ptr::enter_world(&mut world, |_| {
            let (dispatcher, data_dispatcher) = nativeaot_runtime
                .initialize(
                    acacia_script_cs::hosting::abi::ManagedHostKind::Player,
                    Some(&field_map_path),
                )
                .expect("NativeAOT initialize must succeed");
            (data_dispatcher, dispatcher)
        })
        .expect("no world is bound");

    assert!(
        world
            .get_resource::<acacia_script_fields::field_map::FieldMapResource>()
            .is_some(),
        "NativeAOT initialization must load the Weaver-authored field map"
    );

    assert!(
        dispatcher.dispatch_packet.is_some(),
        "dispatch_packet must be populated"
    );
    assert!(
        data_dispatcher.load.is_some(),
        "data load must be populated"
    );
}

/// Snapshot test: record entity X position each frame for 10 frames.
///
/// PlayerMover moves X by Speed * DeltaTime per frame. Recording a
/// reproducible trace guards against regressions in the update math.
#[cfg(feature = "dimension-3d")]
#[test]
fn position_trace_snapshot() {
    let (assembly_dll, _) = build_and_get_paths();

    let _serial = serial();
    let runtime = shared_host().runtime();

    let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";
    let delta_time: f32 = 1.0 / 60.0;
    let frames: u32 = 10;
    let speed: f32 = 10.0;

    // SAFETY: `CreatePlayerMover` is an `[UnmanagedCallersOnly]` method with
    // exactly this signature, takes only plain values, and the shared runtime
    // stays loaded.
    let create_fn: extern "C" fn() -> u64 =
        unsafe { runtime.get_function_pointer(&assembly_dll, helper_type, "CreatePlayerMover") }
            .expect("CreatePlayerMover must be resolvable");

    let dispatcher = proxy_dispatcher(runtime, &assembly_dll);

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
    // Speed is woven: register under the real managed type id and seed the
    // fixed field bytes the woven getter reads from ManagedScriptStore.
    let tid = managed_script_type_id("ScriptTestAssembly.PlayerMover");
    register_script_type(&mut world, tid, "PlayerMover", CallbackMask::ALL);
    attach_script_slot(
        &mut world,
        entity,
        tid,
        gc_handle_value,
        CallbackMask::ALL,
        false,
        true,
    );
    attach_script_field_blob(&mut world, entity, tid, &speed.to_le_bytes(), 4);

    let mut x_positions: Vec<f32> = Vec::with_capacity(frames as usize);

    for _ in 0..frames {
        script_update(&mut world, delta_time);
        let actual_x = world
            .get_component::<Transform3D>(entity)
            .expect("PlayerMover entity must keep its transform")
            .local_position()
            .x;
        let rounded = (actual_x * 1000.0).round() / 1000.0;
        x_positions.push(rounded);
    }

    insta::assert_debug_snapshot!("player_mover_x_trace_10_frames", x_positions);
}

/// Hot-reload serialize/deserialize round-trip test.
///
/// This test validates the reload serializer's contract for WOVEN Tier-1
/// fields: they are ManagedScriptStore-owned (native sparse storage survives
/// the ALC swap),
/// so the managed snapshot must neither save nor restore them. It does NOT
/// perform a full ALC unload/reload (that is covered by `hot_reload_alc`),
/// but instead exercises the serialize -> mutate -> deserialize path that is
/// the core of state preservation during reload.
///
/// Steps:
/// 1. Create a tracked PlayerMover; seed its stored fixed fields with Speed=5
/// 2. Run 60 frames (position advances by 5 * dt * 60)
/// 3. Serialize all tracked instances (snapshot excludes woven Speed)
/// 4. Mutate Speed to 10 through the woven property (writes the store entry)
/// 5. Deserialize the snapshot
/// 6. Verify Speed REMAINS 10: ManagedScriptStore is authoritative and the managed
///    deserializer must not clobber it
/// 7. Run 60 more frames at speed=10
/// 8. Verify total position = 5*dt*60 + 10*dt*60 = 15
///
/// Also verifies that Start() is NOT re-called on already-started instances
/// by checking the StartCounter across the reload boundary.
#[cfg(feature = "dimension-3d")]
#[test]
fn hot_reload_preserves_state_and_applies_new_speed() {
    use acacia_script_cs::ffi::world_ptr::enter_world;

    let (assembly_dll, _) = build_and_get_paths();

    let _serial = serial();
    let runtime = shared_host().runtime();

    let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";
    let delta_time: f32 = 1.0 / 60.0;
    let frames: u32 = 60;

    let dispatcher = proxy_dispatcher(runtime, &assembly_dll);

    // Resolve hot-reload round-trip helpers
    // SAFETY: `CreateTrackedPlayerMover` is an `[UnmanagedCallersOnly]` method
    // with exactly this signature, takes only plain values, and the shared
    // runtime stays loaded.
    let create_tracked_fn: extern "C" fn() -> u64 = unsafe {
        runtime.get_function_pointer(&assembly_dll, helper_type, "CreateTrackedPlayerMover")
    }
    .expect("CreateTrackedPlayerMover");

    // SAFETY: `SerializeTracked` is an `[UnmanagedCallersOnly]` method with
    // exactly this signature, takes only plain values, and the shared runtime
    // stays loaded.
    let serialize_fn: extern "C" fn() -> i32 =
        unsafe { runtime.get_function_pointer(&assembly_dll, helper_type, "SerializeTracked") }
            .expect("SerializeTracked");

    // SAFETY: `DeserializeTracked` is an `[UnmanagedCallersOnly]` method with
    // exactly this signature, takes only plain values, and the shared runtime
    // stays loaded.
    let deserialize_fn: extern "C" fn() -> i32 =
        unsafe { runtime.get_function_pointer(&assembly_dll, helper_type, "DeserializeTracked") }
            .expect("DeserializeTracked");

    // SAFETY: `SetPlayerMoverSpeed` is an `[UnmanagedCallersOnly]` method with
    // exactly this signature, takes only plain values, and the shared runtime
    // stays loaded.
    let set_speed_fn: extern "C" fn(u64, f32) =
        unsafe { runtime.get_function_pointer(&assembly_dll, helper_type, "SetPlayerMoverSpeed") }
            .expect("SetPlayerMoverSpeed");

    // SAFETY: `GetPlayerMoverSpeed` is an `[UnmanagedCallersOnly]` method with
    // exactly this signature, takes only plain values, and the shared runtime
    // stays loaded.
    let get_speed_fn: extern "C" fn(u64) -> f32 =
        unsafe { runtime.get_function_pointer(&assembly_dll, helper_type, "GetPlayerMoverSpeed") }
            .expect("GetPlayerMoverSpeed");

    // Resolve start-counter helpers to verify Start() is not re-called
    // SAFETY: `CreateTrackedStartCounter` is an `[UnmanagedCallersOnly]` method
    // with exactly this signature, takes only plain values, and the shared
    // runtime stays loaded.
    let create_tracked_counter_fn: extern "C" fn() -> u64 = unsafe {
        runtime.get_function_pointer(&assembly_dll, helper_type, "CreateTrackedStartCounter")
    }
    .expect("CreateTrackedStartCounter");

    // SAFETY: `ResetStartCount` is an `[UnmanagedCallersOnly]` method with
    // exactly this signature, takes only plain values, and the shared runtime
    // stays loaded.
    let reset_start_fn: extern "C" fn() =
        unsafe { runtime.get_function_pointer(&assembly_dll, helper_type, "ResetStartCount") }
            .expect("ResetStartCount");

    // SAFETY: `GetStartCount` is an `[UnmanagedCallersOnly]` method with
    // exactly this signature, takes only plain values, and the shared runtime
    // stays loaded.
    let get_start_count_fn: extern "C" fn() -> i32 =
        unsafe { runtime.get_function_pointer(&assembly_dll, helper_type, "GetStartCount") }
            .expect("GetStartCount");

    // --- Setup ---

    let initial_speed: f32 = 5.0;
    let gc_mover = create_tracked_fn();
    assert_ne!(gc_mover, 0, "CreateTrackedPlayerMover must return non-zero");

    reset_start_fn();
    let gc_counter = create_tracked_counter_fn();
    assert_ne!(
        gc_counter, 0,
        "CreateTrackedStartCounter must return non-zero"
    );

    let mut world = World::new();
    insert_dispatcher(&mut world, dispatcher);
    world.insert_resource(ScriptTypeMap::new());
    world.insert_resource(FieldMapResource::from_entries(woven_field_map_entries(
        &assembly_dll,
    )));

    let entity_mover = world.spawn();
    add_transform_3d(&mut world, entity_mover);
    // Speed is woven: real managed type id + fixed store bytes seeded with the
    // initial value (the mover instance itself carries no field state).
    let tid_mover = managed_script_type_id("ScriptTestAssembly.PlayerMover");
    register_script_type(&mut world, tid_mover, "PlayerMover", CallbackMask::ALL);
    attach_script_slot(
        &mut world,
        entity_mover,
        tid_mover,
        gc_mover,
        CallbackMask::ALL,
        false,
        true,
    );
    attach_script_field_blob(
        &mut world,
        entity_mover,
        tid_mover,
        &initial_speed.to_le_bytes(),
        4,
    );

    let entity_counter = world.spawn();
    let tid_counter = managed_script_type_id("ScriptTestAssembly.StartCounter");
    register_script_type(&mut world, tid_counter, "StartCounter", CallbackMask::ALL);
    attach_script_slot(
        &mut world,
        entity_counter,
        tid_counter,
        gc_counter,
        CallbackMask::ALL,
        false,
        true,
    );

    // --- Phase 1: Run 60 frames at speed=5 ---

    for _ in 0..frames {
        script_update(&mut world, delta_time);
    }

    assert_eq!(
        get_start_count_fn(),
        1,
        "Start() must have been called exactly once during phase 1"
    );
    assert!(
        is_script_started(&mut world, entity_mover, tid_mover),
        "PlayerMover must be marked started after phase 1"
    );
    assert!(
        is_script_started(&mut world, entity_counter, tid_counter),
        "StartCounter must be marked started after phase 1"
    );

    // The woven Speed accessors resolve the entity's ManagedScriptStore entry through the ambient
    // world pointer; outside `script_update` the test installs it explicitly,
    // exactly like the dispatch loop does.
    {
        enter_world(&mut world, |_| {
            assert!(
                (get_speed_fn(gc_mover) - initial_speed).abs() < f32::EPSILON,
                "woven Speed must read the store-seeded 5.0 after attach"
            );
        })
        .expect("no world is bound");
    }

    // --- Simulated hot-reload: serialize -> mutate -> deserialize ---

    // Step 1: Serialize all tracked instances. Woven Speed is EXCLUDED from
    // the snapshot (store-owned); the snapshot still holds a tree per instance.
    let serialized_len = serialize_fn();
    assert!(
        serialized_len > 0,
        "serialized data must be non-empty, got {}",
        serialized_len
    );

    // Step 2: Mutate Speed through the woven property (writes fixed store bytes).
    let mutated_speed: f32 = 10.0;
    {
        enter_world(&mut world, |_| {
            set_speed_fn(gc_mover, mutated_speed);
            assert!(
                (get_speed_fn(gc_mover) - mutated_speed).abs() < f32::EPSILON,
                "speed must be 10.0 after mutation"
            );
        })
        .expect("no world is bound");
    }

    // Step 3: Deserialize. The snapshot has no woven fields, so the mutated
    // store value must SURVIVE: in a real reload ManagedScriptStore outlives
    // the ALC swap and is the sole authority for Tier-1 state.
    let rc = deserialize_fn();
    assert_eq!(rc, 0, "DeserializeTracked must succeed");

    let speed_after_deserialize =
        { enter_world(&mut world, |_| get_speed_fn(gc_mover)).expect("no world is bound") };
    assert!(
        (speed_after_deserialize - mutated_speed).abs() < f32::EPSILON,
        "woven Speed is store-owned; deserialize must not clobber it: expected {} got {}",
        mutated_speed,
        speed_after_deserialize
    );

    // --- Phase 2: Run 60 more frames at the mutated speed=10 ---
    // The managed store entries still have started=true, so Start() must NOT be re-called.

    for _ in 0..frames {
        script_update(&mut world, delta_time);
    }

    // Verify Start() was NOT re-called (count should still be 1)
    assert_eq!(
        get_start_count_fn(),
        1,
        "Start() must NOT be re-called after reload; count should remain 1"
    );

    // Verify position from the world: 60 frames at speed=5 then 60 at speed=10.
    // Expected X = 5*(1/60)*60 + 10*(1/60)*60 = 15.0
    let actual_x = world
        .get_component::<Transform3D>(entity_mover)
        .expect("PlayerMover entity must keep its transform")
        .local_position()
        .x;
    assert!(
        (actual_x - 15.0).abs() < 0.5,
        "total X displacement should be ~15.0 (speed 5 then 10, 60 frames each), got {:.4}",
        actual_x,
    );
}

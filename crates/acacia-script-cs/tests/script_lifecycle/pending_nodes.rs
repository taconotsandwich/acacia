/// A node spawned earlier in the same callback has no world pose until the
/// flush. Keeping the world pose under it must throw before the reparent is
/// queued, so the flush leaves the live node where it was; keeping the local
/// pose needs no parent pose and lands at the flush.
#[test]
fn reparent_under_a_pending_parent_keeping_world_pose_throws_before_queueing() {
    use acacia_loader::{AssetServer, HandleState};
    use acacia_script_cs::ffi::world_ptr::enter_world_ptr;
    use acacia_script_cs::types::FfiEntity;
    use acacia_scripting_core::script_commands::{
        begin_script_overlay, end_script_overlay, flush_core_commands, DeferredWorldScope,
    };

    // `ReparentMode` values on the managed side.
    const KEEP_LOCAL_POSE: i32 = 0;
    const KEEP_WORLD_POSE: i32 = 1;

    let (assembly_dll, _) = build_and_get_paths();

    let _serial = serial();
    let runtime = shared_host().runtime();
    initialize_test_serialization(runtime, &assembly_dll);

    let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";
    let reparent_ptr = runtime
        .get_function_pointer(&assembly_dll, helper_type, "ReparentUnderPendingSpawn")
        .expect("ReparentUnderPendingSpawn must be resolvable");
    let reparent: unsafe extern "C" fn(u64, *const u8, u64, i32, *mut u64) -> i32 =
        unsafe { std::mem::transmute(reparent_ptr) };
    let create_ptr = runtime
        .get_function_pointer(&assembly_dll, helper_type, "CreateSerializedNodeSpawner")
        .expect("CreateSerializedNodeSpawner must be resolvable");
    let create: extern "C" fn() -> u64 = unsafe { std::mem::transmute(create_ptr) };

    let asset_id = acacia_core::AssetId::new();
    let toml = format!(
        r#"[node_file]
id = "{tree_id}"
name = "Pending Parent"
format_version = 1

[[node]]
id = "{node_id}"
name = "Root"
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#,
        tree_id = uuid::Uuid::new_v4(),
        node_id = uuid::Uuid::new_v4(),
    );

    let mut world = World::new();
    insert_dispatcher(&mut world, proxy_dispatcher(runtime, &assembly_dll));
    world.insert_resource(ScriptTypeMap::new());
    world.insert_resource(FieldMapResource::from_entries(woven_field_map_entries(
        &assembly_dll,
    )));
    // Installs the dimension guard too, so the edge checks do not depend on
    // which test ran first.
    acacia_node::ensure_node_runtime(&mut world);

    let node_file = acacia_node::parse_node_file(&toml)
        .expect("authored node fixture must satisfy the source schema");
    let packed = acacia_node::binary::write_binary(&node_file)
        .expect("authored node fixture must bake into the runtime format");
    let mut server = AssetServer::new();
    server.register_loader(acacia_node::NodeAssetLoader);
    let handle = server.load_from_bytes::<acacia_node::NodeAsset>(asset_id, &packed);
    assert_eq!(handle.state(), HandleState::Loaded);
    world.insert_resource(server);

    // Live nodes, created outside any deferred scope.
    let keeps_world = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let keeps_local = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);

    let _world_guard =
        enter_world_ptr(&mut world as *mut World).expect("world pointer must be available");
    let type_name = "ScriptTestAssembly.SerializedNodeSpawner";
    let type_id = managed_script_type_id(type_name);
    let register_status = unsafe {
        acacia_script_cs::ffi::script::acacia_script_register_type(
            acacia_script_cs::types::FfiScriptTypeId(type_id.0),
            script_layout_fingerprint(&world, type_id),
            type_name.as_ptr(),
            type_name.len() as i32,
            CallbackMask::NONE.0,
        )
    };
    assert_eq!(register_status, acacia_script_cs::StatusCode::Ok);
    let spawner = FfiEntity::from(world.spawn());
    let gc_handle = create();
    let attach_status = acacia_script_cs::ffi::script::acacia_script_attach(
        spawner,
        acacia_script_cs::types::FfiScriptTypeId(type_id.0),
        acacia_script_cs::types::FfiGCHandle(gc_handle),
    );
    assert_eq!(attach_status, acacia_script_cs::StatusCode::Ok);

    // One committed callback that spawns the asset and reparents `live` under
    // the still-pending root, then the flush. The overlay scope brackets the
    // callback like the managed batch loop does, so no parent overlay outlives it.
    let reparent_in_callback = |world: &mut World, live: acacia_core::Entity, mode: i32| {
        let mut spawned = 0u64;
        begin_script_overlay();
        let scope = DeferredWorldScope::enter(world);
        let status = unsafe {
            reparent(
                gc_handle,
                asset_id.uuid().as_bytes().as_ptr(),
                FfiEntity::from(live).0,
                mode,
                &mut spawned,
            )
        };
        scope.commit();
        end_script_overlay();
        assert_eq!(flush_core_commands(world), acacia_script_cs::StatusCode::Ok);
        (status, acacia_core::Entity::from(FfiEntity(spawned)))
    };

    let (status, root) = reparent_in_callback(&mut world, keeps_world, KEEP_WORLD_POSE);
    assert_eq!(
        status, 1,
        "keeping the world pose under a pending parent must throw"
    );
    assert!(
        acacia_node::is_node_entity(&world, root),
        "the spawn in the same callback must still materialize"
    );
    assert!(
        world
            .get_component::<acacia_ecs::Parent>(keeps_world)
            .is_none(),
        "the throwing reparent must not have been queued"
    );

    let (status, root) = reparent_in_callback(&mut world, keeps_local, KEEP_LOCAL_POSE);
    assert_eq!(
        status, 0,
        "keeping the local pose under a pending parent must succeed"
    );
    assert!(acacia_node::is_node_entity(&world, root));
    assert_eq!(
        world
            .get_component::<acacia_ecs::Parent>(keeps_local)
            .map(|parent| parent.0),
        Some(root),
        "the queued reparent must land under the spawned root at the flush"
    );

    let detach_status = acacia_script_cs::ffi::script::acacia_script_detach(
        spawner,
        acacia_script_cs::types::FfiScriptTypeId(type_id.0),
    );
    assert_eq!(detach_status, acacia_script_cs::StatusCode::Ok);
}

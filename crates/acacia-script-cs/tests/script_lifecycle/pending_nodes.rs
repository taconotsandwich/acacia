/// A node spawned earlier in the same callback has no world pose until the
/// flush. Keeping the world pose under it must throw before the reparent is
/// queued, so the flush leaves the live node where it was; keeping the local
/// pose needs no parent pose and lands at the flush.
#[test]
fn reparent_under_a_pending_parent_keeping_world_pose_throws_before_queueing() {
    use acacia_script_cs::types::FfiEntity;

    // `ReparentMode` values on the managed side.
    const KEEP_LOCAL_POSE: i32 = 0;
    const KEEP_WORLD_POSE: i32 = 1;

    with_pending_spawn_fixture(|world, fixture| {
        // SAFETY: `TestHelper.ReparentUnderPendingSpawn` is an
        // `[UnmanagedCallersOnly]` method with exactly this signature, and the
        // shared runtime stays loaded.
        let reparent: unsafe extern "C" fn(u64, *const u8, u64, i32, *mut u64) -> i32 = unsafe {
            shared_host().runtime().get_function_pointer(
                &fixture.assembly_dll,
                "ScriptTestAssembly.TestHelper, ScriptTestAssembly",
                "ReparentUnderPendingSpawn",
            )
        }
        .expect("ReparentUnderPendingSpawn must be resolvable");

        // Live nodes, created outside any deferred scope.
        let keeps_world = acacia_node::create_node(world, acacia_node::NodeDimension::D3);
        let keeps_local = acacia_node::create_node(world, acacia_node::NodeDimension::D3);

        // Spawns the asset and reparents `live` under the still-pending root.
        let reparent_in_callback = |world: &mut World, live: acacia_core::Entity, mode: i32| {
            // SAFETY: `reparent` was resolved above as `TestHelper.ReparentUnderPendingSpawn` with
            // its exact native signature from the static shared runtime. Its two pointers are the
            // 16 big-endian UUID bytes of `fixture.asset_id`, a temporary that outlives the call,
            // and `spawned`, the exclusive `&mut u64` local of `spawn_in_committed_callback` that
            // the helper writes once; the other arguments are plain values, and `cross_world` lends
            // the world for the managed spawn.
            spawn_in_committed_callback(world, |spawned| unsafe {
                reparent(
                    fixture.gc_handle,
                    fixture.asset_id.uuid().as_bytes().as_ptr(),
                    FfiEntity::from(live).0,
                    mode,
                    spawned,
                )
            })
        };

        let (status, root) = reparent_in_callback(world, keeps_world, KEEP_WORLD_POSE);
        assert_eq!(
            status, 1,
            "keeping the world pose under a pending parent must throw"
        );
        assert!(
            acacia_node::is_node_entity(world, root),
            "the spawn in the same callback must still materialize"
        );
        assert!(
            world
                .get_component::<acacia_ecs::Parent>(keeps_world)
                .is_none(),
            "the throwing reparent must not have been queued"
        );

        let (status, root) = reparent_in_callback(world, keeps_local, KEEP_LOCAL_POSE);
        assert_eq!(
            status, 0,
            "keeping the local pose under a pending parent must succeed"
        );
        assert!(acacia_node::is_node_entity(world, root));
        assert_eq!(
            world
                .get_component::<acacia_ecs::Parent>(keeps_local)
                .map(|parent| parent.0),
            Some(root),
            "the queued reparent must land under the spawned root at the flush"
        );
    });
}

/// Cloning at an explicit pose makes the clone before parenting it, so a
/// pending parent must throw before the clone exists: the flush then adds the
/// spawned root and no parentless clone.
#[test]
fn clone_under_a_pending_parent_with_a_pose_throws_without_leaving_a_clone() {
    use acacia_script_cs::types::FfiEntity;

    fn node_count(world: &World) -> usize {
        world
            .entities()
            .filter(|&entity| acacia_node::is_node_entity(world, entity))
            .count()
    }

    with_pending_spawn_fixture(|world, fixture| {
        // SAFETY: `TestHelper.CloneUnderPendingSpawn` is an
        // `[UnmanagedCallersOnly]` method with exactly this signature, and the
        // shared runtime stays loaded.
        let clone_under: unsafe extern "C" fn(u64, *const u8, u64, *mut u64) -> i32 = unsafe {
            shared_host().runtime().get_function_pointer(
                &fixture.assembly_dll,
                "ScriptTestAssembly.TestHelper, ScriptTestAssembly",
                "CloneUnderPendingSpawn",
            )
        }
        .expect("CloneUnderPendingSpawn must be resolvable");

        // A live source, created outside any deferred scope.
        let source = acacia_node::create_node(world, acacia_node::NodeDimension::D3);
        let nodes_before = node_count(world);

        // SAFETY: `clone_under` was resolved above as `TestHelper.CloneUnderPendingSpawn` with its
        // exact native signature from the static shared runtime. It reads the 16 big-endian UUID
        // bytes of `fixture.asset_id`, a temporary that outlives the call, and writes once through
        // `spawned`, the exclusive `&mut u64` local of `spawn_in_committed_callback`; `cross_world`
        // lends the world for the managed spawn and clone.
        let (status, root) = spawn_in_committed_callback(world, |spawned| unsafe {
            clone_under(
                fixture.gc_handle,
                fixture.asset_id.uuid().as_bytes().as_ptr(),
                FfiEntity::from(source).0,
                spawned,
            )
        });
        assert_eq!(
            status, 1,
            "cloning at a pose under a pending parent must throw"
        );
        assert!(
            acacia_node::is_node_entity(world, root),
            "the spawn in the same callback must still materialize"
        );
        // A clone made before the throw would be a second new node.
        assert_eq!(
            node_count(world),
            nodes_before + 1,
            "the throwing clone must not leave a parentless clone behind"
        );
    });
}

/// The attached spawner and loaded asset a pending-node test drives.
struct PendingSpawnFixture {
    /// The built test assembly, whose `TestHelper` entry point the test calls.
    assembly_dll: std::path::PathBuf,
    /// The attached `SerializedNodeSpawner` the entry point spawns through.
    gc_handle: u64,
    /// The loaded one-node 3D asset the entry point spawns.
    asset_id: acacia_core::AssetId,
}

/// Runs `body` over a world holding the loaded asset and an attached
/// `SerializedNodeSpawner`. `body` borrows the bound world, so its managed
/// calls cross back into it through `cross_world`.
fn with_pending_spawn_fixture(body: impl FnOnce(&mut World, &PendingSpawnFixture)) {
    use acacia_core::AssetState;
    use acacia_loader::AssetServer;
    use acacia_script_cs::ffi::world_ptr::enter_world;
    use acacia_script_cs::types::FfiEntity;

    let (assembly_dll, _) = build_and_get_paths();

    let _serial = serial();
    let runtime = shared_host().runtime();
    initialize_test_serialization(runtime, &assembly_dll);

    let helper_type = "ScriptTestAssembly.TestHelper, ScriptTestAssembly";
    // SAFETY: `CreateSerializedNodeSpawner` is an `[UnmanagedCallersOnly]`
    // method with exactly this signature, takes only plain values, and the
    // shared runtime stays loaded.
    let create: extern "C" fn() -> u64 = unsafe {
        runtime.get_function_pointer(&assembly_dll, helper_type, "CreateSerializedNodeSpawner")
    }
    .expect("CreateSerializedNodeSpawner must be resolvable");

    let asset_id = acacia_core::AssetId::new();
    let toml = format!(
        r#"[node_file]
id = "{tree_id}"
name = "Pending Parent"
format_version = {NODE_FORMAT}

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
    assert_eq!(handle.state(), AssetState::Loaded);
    world.insert_resource(server);

    enter_world(&mut world, |scope| {
        let type_name = "ScriptTestAssembly.SerializedNodeSpawner";
        let type_id = managed_script_type_id(type_name);
        let fingerprint = scope.with_mut(|world| script_layout_fingerprint(world, type_id));
        // SAFETY: `type_name` is a `'static` UTF-8 literal, so `name_ptr` and `name_len` (its byte
        // length, positive and far below `i32::MAX`) describe exactly its bytes, which is all the
        // `# Safety` section of `acacia_script_register_type` asks; the registry copies the name
        // before returning.
        let register_status = unsafe {
            acacia_script_cs::ffi::script::acacia_script_register_type(
                acacia_script_cs::types::FfiScriptTypeId(type_id.0),
                fingerprint,
                type_name.as_ptr(),
                type_name.len() as i32,
                CallbackMask::NONE.0,
            )
        };
        assert_eq!(register_status, acacia_script_cs::StatusCode::Ok);
        let spawner = scope.with_mut(|world| FfiEntity::from(world.spawn()));
        let gc_handle = create();
        let attach_status = acacia_script_cs::ffi::script::acacia_script_attach(
            spawner,
            acacia_script_cs::types::FfiScriptTypeId(type_id.0),
            acacia_script_cs::types::FfiGCHandle(gc_handle),
        );
        assert_eq!(attach_status, acacia_script_cs::StatusCode::Ok);

        scope.with_mut(|world| {
            body(
                world,
                &PendingSpawnFixture {
                    assembly_dll,
                    gc_handle,
                    asset_id,
                },
            );
        });

        let detach_status = acacia_script_cs::ffi::script::acacia_script_detach(
            spawner,
            acacia_script_cs::types::FfiScriptTypeId(type_id.0),
        );
        assert_eq!(detach_status, acacia_script_cs::StatusCode::Ok);
    })
    .expect("no world is bound");
}

/// Runs `call` as one committed script callback, then the flush, and returns
/// its status and the root it spawned. The overlay scope brackets the callback
/// like the managed batch loop does, so no parent overlay outlives it.
fn spawn_in_committed_callback(
    world: &mut World,
    call: impl FnOnce(&mut u64) -> i32,
) -> (i32, acacia_core::Entity) {
    use acacia_script_cs::ffi::world_ptr::cross_world;
    use acacia_script_cs::types::FfiEntity;
    use acacia_scripting_core::script_commands::{
        DeferredWorldScope, begin_script_overlay, end_script_overlay, flush_core_commands,
    };

    let mut spawned = 0u64;
    begin_script_overlay();
    let mut scope = DeferredWorldScope::enter(world);
    let status = cross_world(scope.world(), || call(&mut spawned));
    scope.commit();
    end_script_overlay();
    assert_eq!(flush_core_commands(world), acacia_script_cs::StatusCode::Ok);
    (status, acacia_core::Entity::from(FfiEntity(spawned)))
}

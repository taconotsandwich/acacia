use super::*;
#[path = "network/input.rs"]
mod input;
use acacia_core::{AssetId, Entity};
use acacia_loader::{AssetServer, Handle, HandleState};
use acacia_net::core::net::ConnectionId;
use acacia_net::replication::script::discover_world_script_replication_catalog;
use acacia_net::replication::{
    EcsIrClientReplication, EcsIrMessage, EcsIrServerReplication, EcsIrSnapshotBatch,
    NetworkEntityMappings, NetworkEntityRegistry, ReplicationBridgeRole, ReplicationBridgeSession,
    ScriptReplicationCatalog, decode_ecs_ir_message,
};
use acacia_node::{NodeAsset, NodeFile, NodeInstanceSource, NodeInstantiationOptions};
use acacia_script_cs::ffi::world_ptr::enter_world;
use acacia_scripting_core::{ScriptDispatchScope, ScriptMutationJournal};

const PEER: ConnectionId = ConnectionId(7);
const ACTOR: &str = "ScriptTestAssembly.NetworkActor";

struct Probe {
    create: extern "C" fn() -> u64,
    send_input: extern "C" fn(u64, i32) -> i32,
    verify_input: extern "C" fn(u64, i32, u32) -> i32,
    set_position: extern "C" fn(u64, f32) -> i32,
    verify_position: extern "C" fn(u64, f32, f32) -> i32,
    set: extern "C" fn(u64, i32) -> i32,
    verify: extern "C" fn(u64, i32, i32) -> i32,
    clock: extern "C" fn(u64, f64) -> i32,
    register: extern "C" fn(u64, u64, u16) -> i32,
}

impl Probe {
    fn load(runtime: &CoreClrRuntime, assembly: &Path) -> Self {
        acacia_net::ffi::retain_managed_exports();
        let name = "ScriptTestAssembly.NetworkActorProbe, ScriptTestAssembly";
        unsafe {
            Self {
                send_input: std::mem::transmute::<
                    *mut std::ffi::c_void,
                    extern "C" fn(u64, i32) -> i32,
                >(
                    runtime
                        .get_function_pointer(assembly, name, "SendInput")
                        .unwrap(),
                ),
                verify_input: std::mem::transmute::<
                    *mut std::ffi::c_void,
                    extern "C" fn(u64, i32, u32) -> i32,
                >(
                    runtime
                        .get_function_pointer(assembly, name, "VerifyInput")
                        .unwrap(),
                ),
                set_position: std::mem::transmute::<
                    *mut std::ffi::c_void,
                    extern "C" fn(u64, f32) -> i32,
                >(
                    runtime
                        .get_function_pointer(assembly, name, "SetPosition")
                        .unwrap(),
                ),
                verify_position: std::mem::transmute::<
                    *mut std::ffi::c_void,
                    extern "C" fn(u64, f32, f32) -> i32,
                >(
                    runtime
                        .get_function_pointer(assembly, name, "VerifyPosition")
                        .unwrap(),
                ),
                register: std::mem::transmute::<
                    *mut std::ffi::c_void,
                    extern "C" fn(u64, u64, u16) -> i32,
                >(
                    runtime
                        .get_function_pointer(assembly, name, "RegisterNetworkActor")
                        .unwrap(),
                ),
                clock: std::mem::transmute::<*mut std::ffi::c_void, extern "C" fn(u64, f64) -> i32>(
                    runtime
                        .get_function_pointer(assembly, name, "VerifyClock")
                        .unwrap(),
                ),
                create: std::mem::transmute::<*mut std::ffi::c_void, extern "C" fn() -> u64>(
                    runtime
                        .get_function_pointer(assembly, name, "Create")
                        .unwrap(),
                ),
                set: std::mem::transmute::<*mut std::ffi::c_void, extern "C" fn(u64, i32) -> i32>(
                    runtime
                        .get_function_pointer(assembly, name, "SetState")
                        .unwrap(),
                ),
                verify: std::mem::transmute::<
                    *mut std::ffi::c_void,
                    extern "C" fn(u64, i32, i32) -> i32,
                >(
                    runtime
                        .get_function_pointer(assembly, name, "Verify")
                        .unwrap(),
                ),
            }
        }
    }
}

fn fixture(
    assembly: &Path,
    probe: &Probe,
    asset: AssetId,
    file: &NodeFile,
) -> (World, Handle<NodeAsset>, ScriptReplicationCatalog) {
    let mut world = World::new();
    insert_dispatcher(
        &mut world,
        proxy_dispatcher(shared_host().runtime(), assembly),
    );
    world.insert_resource(ScriptTypeMap::new());
    world.insert_resource(ScriptMutationJournal::default());
    world.insert_resource(ScriptDispatchScope::new(
        acacia_scripting_ffi::systems::run_script_dispatch_scope_dyn,
    ));
    let fields =
        acacia_scripting_core::field_map::load_named_field_map(&woven_metadata_dir(assembly))
            .unwrap();
    assert!(
        fields
            .get_by_name(ACTOR)
            .unwrap()
            .fields
            .iter()
            .any(|field| field.replication.replicated)
    );
    let actor_fields = fields.get_by_name(ACTOR).unwrap().clone();
    let mut selected_fields = FieldMapResource::from_entries(vec![actor_fields]);
    selected_fields.register_name(ACTOR.to_owned(), managed_script_type_id(ACTOR).0);
    insert_script_field_metadata(&mut world, selected_fields);
    acacia_node::ensure_node_runtime(&mut world);
    acacia_scripting_core::PendingScriptFields::register(&mut world);
    acacia_scripting_core::ScriptReferenceTable::register(&mut world);
    world.insert_resource(NetworkEntityMappings::new());
    world.insert_resource(NetworkEntityRegistry::new());
    let mut loader = AssetServer::new();
    loader.register_loader(acacia_node::NodeAssetLoader);
    let bytes = acacia_node::binary::write_binary(file).unwrap();
    let handle = loader.load_from_bytes::<NodeAsset>(asset, &bytes);
    assert_eq!(handle.state(), HandleState::Loaded);
    world.insert_resource(loader);
    let type_id = managed_script_type_id(ACTOR);
    enter_world(&mut world, |scope| {
        let fingerprint = scope.with_mut(|world| script_layout_fingerprint(world, type_id));
        assert_eq!(
            (probe.register)(
                type_id.0,
                fingerprint,
                CallbackMask::CB_AWAKE | CallbackMask::CB_UPDATE,
            ),
            0
        );
    })
    .expect("no world is bound");
    let catalog = discover_world_script_replication_catalog(&world).unwrap();
    (world, handle, catalog)
}

fn attach(world: &mut World, entity: Entity, probe: &Probe) -> u64 {
    enter_world(world, |_| {
        let handle = (probe.create)();
        assert_ne!(handle, 0);
        let status = acacia_script_cs::ffi::script::acacia_script_attach(
            acacia_script_cs::types::FfiEntity(
                ((entity.generation() as u64) << 32) | u64::from(entity.index()),
            ),
            acacia_script_cs::types::FfiScriptTypeId(managed_script_type_id(ACTOR).0),
            acacia_script_cs::types::FfiGCHandle(handle),
        );
        assert_eq!(status, acacia_script_cs::StatusCode::Ok);
        handle
    })
    .expect("no world is bound")
}

fn emit(
    world: &mut World,
    catalog: &ScriptReplicationCatalog,
    server: &mut EcsIrServerReplication,
    bridge: &ReplicationBridgeSession,
) -> EcsIrSnapshotBatch {
    let mutations = world.resource_mut::<ScriptMutationJournal>().drain();
    assert!(
        !mutations.is_empty(),
        "managed writes must reach the replication journal"
    );
    let report = server
        .emit(world, catalog, &[PEER], bridge, &mutations)
        .unwrap();
    assert!(report.terminal_failures().is_empty(), "{report:?}");
    let mut bytes = vec![0; bridge.next_outbound_len().unwrap().unwrap()];
    let lease = bridge.lease_outbound_into(&mut bytes).unwrap().unwrap();
    bridge.complete_outbound(lease.id, true).unwrap();
    match decode_ecs_ir_message(&bytes).unwrap() {
        EcsIrMessage::Snapshot(batch) => batch,
        other => panic!("unexpected message {other:?}"),
    }
}

fn verify(world: &mut World, probe: &Probe, handle: u64, health: i32, awake: i32) {
    script_update(world, 0.016);
    enter_world(world, |_| {
        assert_eq!((probe.verify)(handle, health, awake), 0);
    })
    .expect("no world is bound");
}

const SOURCE_DIRECTORY: &str = "ACACIA_CLR_NETWORK_FIXTURE_SOURCE";
const TEST_NAME: &str =
    "network::compiled_clr_asset_replication_preserves_initial_state_before_awake";

fn source_process(directory: &Path) {
    let (assembly, _) = build_and_get_paths();
    let _serial = serial();
    let probe = Probe::load(shared_host().runtime(), &assembly);
    let asset = AssetId::from_uuid(
        uuid::Uuid::from_slice(&std::fs::read(directory.join("asset-id")).unwrap()).unwrap(),
    );
    let file = acacia_node::parse_node_file(
        &std::fs::read_to_string(directory.join("actor.acacia")).unwrap(),
    )
    .unwrap();
    let (mut source, _source_asset, catalog) = fixture(&assembly, &probe, asset, &file);
    let registry = source
        .remove_resource::<acacia_node::NodeComponentRegistry>()
        .unwrap();
    let spawned = acacia_node::instantiate_node_file_with_sources(
        &mut source,
        &registry,
        &file,
        NodeInstantiationOptions {
            asset_id: Some(asset),
            ..Default::default()
        },
    )
    .unwrap();
    source.insert_resource(registry);
    acacia_node::mark_node_entities(&mut source, &spawned.load.all_entities);
    let entity = spawned.load.root_entities[0];
    let handle = attach(&mut source, entity, &probe);
    let bridge = ReplicationBridgeSession::new();
    bridge.transition(ReplicationBridgeRole::Server, 1).unwrap();
    bridge.connect_peer(PEER).unwrap();
    source.insert_resource(bridge.clone());
    source.insert_resource(acacia_scripting_core::time::TimeResource {
        fixed_tick_count: 300,
        fixed_elapsed: 5.0,
        ..Default::default()
    });
    {
        enter_world(&mut source, |_| {
            assert_eq!((probe.clock)(300, 5.0), 0);
        })
        .expect("no world is bound");
    }
    let mut server = EcsIrServerReplication::new();
    for (name, health) in [("initial", 120), ("update", 70)] {
        {
            enter_world(&mut source, |_| {
                assert_eq!((probe.set)(handle, health), 0);
            })
            .expect("no world is bound");
        }
        let batch = emit(&mut source, &catalog, &mut server, &bridge);
        let bytes =
            acacia_net::replication::encode_ecs_ir_message(&EcsIrMessage::Snapshot(batch)).unwrap();
        std::fs::write(directory.join(name), bytes).unwrap();
    }
    {
        enter_world(&mut source, |scope| {
            scope.with_mut(|world| world.despawn_recursive(entity));
            scope.with_mut(|world| assert_eq!(world.alive_count(), 0));
        })
        .expect("no world is bound");
    }
    input::verify_compiled_input_rpc(&mut source, &probe);
}

fn read_batch(directory: &Path, name: &str) -> EcsIrSnapshotBatch {
    let bytes = std::fs::read(directory.join(name)).unwrap();
    match decode_ecs_ir_message(&bytes).unwrap() {
        EcsIrMessage::Snapshot(batch) => batch,
        other => panic!("unexpected message {other:?}"),
    }
}

#[test]
fn compiled_clr_asset_replication_preserves_initial_state_before_awake() {
    if let Some(directory) = std::env::var_os(SOURCE_DIRECTORY) {
        source_process(Path::new(&directory));
        return;
    }
    // Each process owns its CLR field caches, exactly as a server and client do.
    let directory = tempfile::tempdir().unwrap();
    let asset = AssetId::new();
    let root = uuid::Uuid::new_v4();
    let child = uuid::Uuid::new_v4();
    let authored = format!(
        r#"
[node_file]
id = "{root}"
name = "Network Actor"
format_version = 1
[[node]]
id = "{root}"
name = "Actor"
dimension = "general"
[node.scripts."{ACTOR}"]
Health = 5
LocalLabel = "asset-private"
[[node]]
id = "{child}"
parent = "{root}"
name = "Visual"
dimension = "general"
"#
    );
    std::fs::write(directory.path().join("actor.acacia"), &authored).unwrap();
    std::fs::write(directory.path().join("asset-id"), asset.uuid().as_bytes()).unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", TEST_NAME, "--test-threads=1", "--nocapture"])
        .env(SOURCE_DIRECTORY, directory.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "CLR source process failed: {}\n{}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    let (assembly, _) = build_and_get_paths();
    let _serial = serial();
    let probe = Probe::load(shared_host().runtime(), &assembly);
    let file = acacia_node::parse_node_file(&authored).unwrap();
    let (mut target, _target_asset, catalog) = fixture(&assembly, &probe, asset, &file);
    let initial = read_batch(directory.path(), "initial");
    assert_eq!(initial.spawns().len(), 2);
    assert_eq!(initial.scripts().len(), 1);
    let id = initial
        .nodes()
        .iter()
        .find(|node| node.source.unwrap().source_node == root)
        .unwrap()
        .entity;
    let mut client = EcsIrClientReplication::default();
    client
        .apply_snapshot(&mut target, PEER, &catalog, &initial)
        .unwrap();
    let replica = target
        .resource::<NetworkEntityMappings>()
        .resolve_inbound(PEER, id)
        .unwrap()
        .unwrap();
    assert_eq!(target.alive_count(), 2);
    assert_eq!(
        target
            .get_component::<NodeInstanceSource>(replica)
            .unwrap()
            .asset_id,
        Some(asset)
    );
    assert_eq!(
        target
            .get_component::<acacia_ecs::hierarchy::Children>(replica)
            .unwrap()
            .0
            .len(),
        1
    );
    let handle = attach(&mut target, replica, &probe);
    verify(&mut target, &probe, handle, 120, 120);
    let update = read_batch(directory.path(), "update");
    client
        .apply_snapshot(&mut target, PEER, &catalog, &update)
        .unwrap();
    verify(&mut target, &probe, handle, 70, 120);
    assert_eq!(client.clear_peer(&mut target, PEER).unwrap(), 2);
    assert_eq!(target.alive_count(), 0);
}

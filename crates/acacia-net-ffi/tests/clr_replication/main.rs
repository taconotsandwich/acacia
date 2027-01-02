#![cfg(not(target_arch = "wasm32"))]

use acacia_core::engine::EntityBits;
use acacia_net::engine::connection_id;
use std::path::{Path, PathBuf};
use std::sync::{MutexGuard, OnceLock};

use acacia_core::{AssetId, AssetState, Entity};
use acacia_ecs::world::World;
use acacia_loader::{AssetServer, Handle};
use acacia_net::SessionRole;
use acacia_net::core::net::ConnectionId;
use acacia_net::replication::script::discover_world_script_replication_catalog;
use acacia_net::replication::{
    ClientReplication, NetworkEntityMappings, NetworkEntityRegistry, ReplicationBridgeSession, ReplicationMessage,
    ScriptReplicationCatalog, ServerReplication, SnapshotBatch, decode_replication_message,
};
use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;
use acacia_node::{NodeAsset, NodeFile, NodeInstanceSource, NodeInstantiationOptions};
use acacia_script_cs::ffi::world_ptr::enter_world;
use acacia_script_cs::hosting::runtime::CoreClrRuntime;
use acacia_script_cs::systems::script_update;
use acacia_script_cs::test_harness::{
    CoreClrTestHost, insert_script_field_metadata, install_fixture_world, managed_script_type_id,
};
use acacia_script_fields::field_map::FieldMapResource;
use acacia_scripting_build::script_test_assembly::{
    ScriptTestAssemblyPaths, build_script_test_assembly, emit_script_test_metadata,
};
use acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId};
use acacia_scripting_core::{ScriptDispatchScope, ScriptMutationJournal};

mod input;

const PEER: ConnectionId = connection_id(7);
const ACTOR: &str = "ScriptTestAssembly.NetworkActor";

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn staged_paths() -> &'static ScriptTestAssemblyPaths {
    static PATHS: OnceLock<ScriptTestAssemblyPaths> = OnceLock::new();
    PATHS.get_or_init(|| {
        acacia_net_ffi::register();
        build_script_test_assembly(&workspace_root()).expect("stage ScriptTestAssembly")
    })
}

fn test_host() -> (&'static CoreClrTestHost, PathBuf) {
    let paths = staged_paths();
    let host = CoreClrTestHost::shared(&paths.runtime_config).expect("CoreCLR host init should succeed");
    (host, paths.assembly_dll.clone())
}

fn serial() -> MutexGuard<'static, ()> {
    test_host().0.serial()
}

fn woven_metadata_dir() -> PathBuf {
    static BIN_OUTPUT: OnceLock<PathBuf> = OnceLock::new();
    BIN_OUTPUT
        .get_or_init(|| {
            emit_script_test_metadata(&workspace_root(), staged_paths(), "aggregate-lifecycle-field-map", true)
                .expect("Weaver metadata extraction must accept the exact woven fixture")
        })
        .clone()
}

fn script_layout_fingerprint(world: &World, type_id: ScriptTypeId) -> u64 {
    world
        .resource::<FieldMapResource>()
        .get_by_id(type_id.value())
        .expect("registered script field metadata")
        .layout_fingerprint
}

struct Probe {
    create: extern "C" fn() -> u64,
    send_input: extern "C" fn(u64, i32) -> i32,
    verify_input: extern "C" fn(u64, i32, u32) -> i32,
    set_position: extern "C" fn(u64, f32) -> i32,
    verify_position: extern "C" fn(u64, f32, f32) -> i32,
    set: extern "C" fn(u64, i32) -> i32,
    verify: extern "C" fn(u64, i32, i32) -> i32,
    clock: extern "C" fn(u64, f64) -> i32,
    register: extern "C" fn(u64, u64, u32) -> i32,
    send_show_target: extern "C" fn(u64, u64) -> i32,
    verify_target: extern "C" fn(u64, u64) -> i32,
    send_echo: extern "C" fn(u64) -> i32,
    verify_order: extern "C" fn(u64) -> i32,
}

impl Probe {
    fn load(runtime: &CoreClrRuntime, assembly: &Path) -> Self {
        acacia_net_ffi::retain_domain_ffi_exports();
        let name = "ScriptTestAssembly.NetworkActorProbe, ScriptTestAssembly";
        let orders = "ScriptTestAssembly.NetworkOrderProbe, ScriptTestAssembly";
        // SAFETY: each field names an `[UnmanagedCallersOnly]` method of
        // `NetworkActorProbe` or `NetworkOrderProbe` whose signature is the
        // field's type. They take only plain values, and the shared runtime
        // stays loaded.
        unsafe {
            Self {
                send_input: runtime.get_function_pointer(assembly, name, "SendInput").unwrap(),
                verify_input: runtime.get_function_pointer(assembly, name, "VerifyInput").unwrap(),
                set_position: runtime.get_function_pointer(assembly, name, "SetPosition").unwrap(),
                verify_position: runtime.get_function_pointer(assembly, name, "VerifyPosition").unwrap(),
                register: runtime
                    .get_function_pointer(assembly, name, "RegisterNetworkActor")
                    .unwrap(),
                clock: runtime.get_function_pointer(assembly, name, "VerifyClock").unwrap(),
                create: runtime.get_function_pointer(assembly, name, "Create").unwrap(),
                set: runtime.get_function_pointer(assembly, name, "SetState").unwrap(),
                verify: runtime.get_function_pointer(assembly, name, "Verify").unwrap(),
                send_show_target: runtime.get_function_pointer(assembly, name, "SendShowTarget").unwrap(),
                verify_target: runtime.get_function_pointer(assembly, name, "VerifyTarget").unwrap(),
                send_echo: runtime.get_function_pointer(assembly, orders, "SendEcho").unwrap(),
                verify_order: runtime.get_function_pointer(assembly, orders, "VerifyOrder").unwrap(),
            }
        }
    }
}

fn fixture(
    host: &CoreClrTestHost,
    assembly: &Path,
    probe: &Probe,
    asset: AssetId,
    file: &NodeFile,
) -> (World, Handle<NodeAsset>, ScriptReplicationCatalog) {
    let mut world = World::new();
    acacia_net_ffi::register();
    let dispatcher = host
        .proxy_dispatcher(assembly)
        .expect("ProxyDispatchPacket must be resolvable");
    install_fixture_world(&mut world, dispatcher);
    world.insert_resource(ScriptMutationJournal::default());
    world.insert_resource(ScriptDispatchScope::new(
        acacia_scripting_ffi::systems::run_script_dispatch_scope_dyn,
    ));
    let fields = acacia_script_fields::field_map::load_named_field_map(&woven_metadata_dir()).unwrap();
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
    selected_fields.register_name(ACTOR.to_owned(), managed_script_type_id(ACTOR).value());
    insert_script_field_metadata(&mut world, selected_fields);
    acacia_node::ensure_node_runtime(&mut world);
    acacia_script_fields::PendingScriptFields::register(&mut world);
    acacia_script_fields::ScriptReferenceTable::register(&mut world);
    world.insert_resource(NetworkEntityMappings::new());
    world.insert_resource(NetworkEntityRegistry::new());
    let mut loader = AssetServer::new();
    loader.register_loader(acacia_node::NodeAssetLoader);
    let bytes = acacia_node::binary::write::write_binary(file).unwrap();
    let handle = loader.load_from_bytes::<NodeAsset>(asset, &bytes);
    assert_eq!(handle.state(), AssetState::Loaded);
    world.insert_resource(loader);
    let type_id = managed_script_type_id(ACTOR);
    enter_world(&mut world, |scope| {
        let fingerprint = scope.with_mut(|world| script_layout_fingerprint(world, type_id));
        assert_eq!(
            (probe.register)(
                type_id.value(),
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

/// The bits C# reads as the entity's `Entity.Bits`.
fn entity_bits(entity: Entity) -> u64 {
    ((entity.generation() as u64) << 32) | u64::from(entity.index())
}

fn attach(world: &mut World, entity: Entity, probe: &Probe) -> u64 {
    enter_world(world, |_| {
        let handle = (probe.create)();
        assert_ne!(handle, 0);
        let status = acacia_script_cs::ffi::script::acacia_script_attach(
            acacia_script_cs::types::FfiEntity(entity_bits(entity)),
            acacia_script_cs::types::FfiScriptTypeId(managed_script_type_id(ACTOR).value()),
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
    server: &mut ServerReplication,
    bridge: &ReplicationBridgeSession,
) -> SnapshotBatch {
    let mutations = world.resource_mut::<ScriptMutationJournal>().drain();
    assert!(
        !mutations.is_empty(),
        "managed writes must reach the replication journal"
    );
    let report = server.emit(world, catalog, &[PEER], bridge, &mutations).unwrap();
    assert!(report.terminal_failures().is_empty(), "{report:?}");
    let mut bytes = vec![0; bridge.next_outbound_len().unwrap().unwrap()];
    let lease = bridge.lease_outbound_into(&mut bytes).unwrap().unwrap();
    bridge.complete_outbound(lease.id, true).unwrap();
    match decode_replication_message(&bytes).unwrap() {
        ReplicationMessage::Snapshot(batch) => batch,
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
const TEST_NAME: &str = "compiled_clr_asset_replication_preserves_initial_state_before_awake";

fn source_process(directory: &Path) {
    let (host, assembly) = test_host();
    let _serial = serial();
    let probe = Probe::load(host.runtime(), &assembly);
    let asset =
        AssetId::from_uuid(uuid::Uuid::from_slice(&std::fs::read(directory.join("asset-id")).unwrap()).unwrap());
    let file = acacia_node::parse_node_file(&std::fs::read_to_string(directory.join("actor.acacia")).unwrap()).unwrap();
    let (mut source, _source_asset, catalog) = fixture(host, &assembly, &probe, asset, &file);
    let registry = source.remove_resource::<acacia_node::NodeComponentRegistry>().unwrap();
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
    bridge.transition(SessionRole::Server, 1).unwrap();
    bridge.connect_peer(PEER).unwrap();
    source.insert_resource(bridge.clone());
    let mut time = acacia_app::engine::TimeState::new().into_time();
    let state = acacia_app::engine::TimeState::of_mut(&mut time);
    state.set_fixed_tick_count(300);
    state.set_fixed_elapsed_secs(5.0);
    source.insert_resource(time);
    {
        enter_world(&mut source, |_| {
            assert_eq!((probe.clock)(300, 5.0), 0);
        })
        .expect("no world is bound");
    }
    let mut server = ServerReplication::new();
    for (name, health) in [("initial", 120), ("update", 70)] {
        {
            enter_world(&mut source, |_| {
                assert_eq!((probe.set)(handle, health), 0);
            })
            .expect("no world is bound");
        }
        let batch = emit(&mut source, &catalog, &mut server, &bridge);
        let bytes = acacia_net::replication::encode_replication_message(&ReplicationMessage::Snapshot(batch)).unwrap();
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

fn read_batch(directory: &Path, name: &str) -> SnapshotBatch {
    let bytes = std::fs::read(directory.join(name)).unwrap();
    match decode_replication_message(&bytes).unwrap() {
        ReplicationMessage::Snapshot(batch) => batch,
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
format_version = {NODE_FORMAT}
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
    std::fs::write(directory.path().join("asset-id"), asset.value().as_bytes()).unwrap();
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
    let (host, assembly) = test_host();
    let _serial = serial();
    let probe = Probe::load(host.runtime(), &assembly);
    let file = acacia_node::parse_node_file(&authored).unwrap();
    let (mut target, _target_asset, catalog) = fixture(host, &assembly, &probe, asset, &file);
    let initial = read_batch(directory.path(), "initial");
    assert_eq!(initial.spawns().len(), 2);
    assert_eq!(initial.scripts().len(), 1);
    let id = initial
        .nodes()
        .iter()
        .find(|node| node.source.unwrap().source_node == root)
        .unwrap()
        .entity;
    let mut client = ClientReplication::default();
    client.apply_snapshot(&mut target, PEER, &catalog, &initial).unwrap();
    let replica = target.resource::<NetworkEntityMappings>().resolve(PEER, id).unwrap();
    assert_eq!(target.alive_count(), 2);
    assert_eq!(
        target.get_component::<NodeInstanceSource>(replica).unwrap().asset_id,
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
    client.apply_snapshot(&mut target, PEER, &catalog, &update).unwrap();
    verify(&mut target, &probe, handle, 70, 120);
    assert_eq!(client.clear_peer(&mut target, PEER).unwrap(), 2);
    assert_eq!(target.alive_count(), 0);
}

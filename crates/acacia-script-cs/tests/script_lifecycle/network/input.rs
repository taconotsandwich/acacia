use super::*;
use acacia_app::App;
use acacia_ecs::WorldAccess;
use acacia_net::replication::{
    EcsIrReplicationPlugin, EcsIrReplicationStatus, NetworkEntityRegistry,
};
use acacia_script_rs::rpc::ScriptRpcMethods;
use acacia_script_rs::{script, NativeScriptRegistry, ScriptCtx};
use std::sync::Arc;

#[script(network_contract = "Acacia.Test.Actor")]
#[allow(non_snake_case)]
#[derive(Clone, Default)]
struct ActorMirror {
    #[replicated]
    Health: i32,
}

#[acacia_net::network_methods]
impl ActorMirror {
    #[server_rpc(name = "ApplyInput")]
    fn apply_input(&mut self, _ctx: &mut ScriptCtx<'_>, health: i32) {
        self.Health = health;
    }
}

fn rust_client() -> (App, Arc<NativeScriptRegistry>) {
    let mut client = App::new();
    let mut registry = NativeScriptRegistry::new();
    registry.register_linked(None).unwrap();
    acacia_script_rs::register_script_components(&mut client.world, &mut registry).unwrap();
    let registry = Arc::new(registry);
    acacia_script_rs::install_native_script_teardown_observer(&mut client.world, registry.clone());
    client.world.insert_resource(
        acacia_net::replication::script::NativeScriptReplication::new(registry.clone()).unwrap(),
    );
    client.add_plugin(EcsIrReplicationPlugin);
    let bridge = client.world.resource::<ReplicationBridgeSession>();
    bridge.transition(ReplicationBridgeRole::Client, 1).unwrap();
    bridge.connect_peer(PEER).unwrap();
    drop(bridge);
    (client, registry)
}

fn transfer(source: &App, target: &App) {
    let source = source.world.resource::<ReplicationBridgeSession>();
    let target = target.world.resource::<ReplicationBridgeSession>();
    while let Some(length) = source.next_outbound_len().unwrap() {
        let mut bytes = vec![0; length];
        let lease = source.lease_outbound_into(&mut bytes).unwrap().unwrap();
        target.push_inbound(lease.peer, &bytes).unwrap();
        source.complete_outbound(lease.id, true).unwrap();
    }
}

fn pump(server: &mut App, client: &mut App, registry: &NativeScriptRegistry) {
    for _ in 0..10 {
        server.update();
        transfer(server, client);
        client.update();
        let report = acacia_script_rs::attach_pending_native_scripts(&mut client.world, registry);
        assert!(report.failures.is_empty(), "{:?}", report.failures);
        transfer(client, server);
    }
}

pub(super) fn verify_compiled_input_rpc(source: &mut World, probe: &Probe) {
    let entity = source.spawn();
    attach(source, entity, probe);
    let (mut client, registry) = rust_client();
    let mut server = App::new();
    server.world = std::mem::take(source);
    server.add_plugin(EcsIrReplicationPlugin);
    acacia_net::replication::set_network_owner(&mut server.world, entity, Some(PEER)).unwrap();
    pump(&mut server, &mut client, &registry);
    for app in [&server, &client] {
        let status = app.world.resource::<EcsIrReplicationStatus>();
        assert!(status.peer_ready(PEER), "{status:?}");
    }
    let id = server
        .world
        .resource::<NetworkEntityRegistry>()
        .id_for(entity)
        .unwrap();
    let replica = client
        .world
        .resource::<NetworkEntityMappings>()
        .resolve_inbound(PEER, id)
        .unwrap()
        .unwrap();
    let method = ActorMirror::RPC_METHODS[0];
    let metadata = server
        .world
        .resource::<acacia_net::rpc::ScriptRpcInbox>()
        .method(method.id)
        .unwrap();
    assert_ne!(metadata.script_type, method.script_type);
    assert_eq!(metadata.signature, method.signature);
    let component = registry
        .get(ScriptTypeId(method.script_type))
        .unwrap()
        .component_type_id()
        .unwrap();
    let mut previous_snapshot = 0;
    for input in [u32::MAX, 0] {
        let mut bytes = Vec::new();
        acacia_net::core::codec::encode_bounded_into_str(&(55_i32,), &mut bytes).unwrap();
        acacia_net::rpc::queue_script_rpc(
            &mut client.world,
            replica,
            method.id,
            input,
            None,
            &bytes,
        )
        .unwrap();
        pump(&mut server, &mut client, &registry);
        let ack =
            acacia_net::replication::network_input_ack(&client.world, replica, method.script_type)
                .expect("compiled C# handler must acknowledge its input in the replicated state");
        assert_eq!(ack.sequence, acacia_net::prediction::InputSeq(input));
        assert_eq!(ack.server_tick, 300);
        assert!(ack.snapshot_sequence > previous_snapshot);
        previous_snapshot = ack.snapshot_sequence;
        let actor = acacia_script_rs::read_component::<ActorMirror>(
            WorldAccess::from_shared(&client.world),
            replica,
            component,
        )
        .unwrap();
        assert_eq!(actor.Health, 55);
    }
    *source = server.world;
    let _binding = enter_world_ptr(source as *mut World).unwrap();
    source.despawn(entity);
    assert_eq!(source.alive_count(), 0);
}

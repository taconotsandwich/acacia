#![cfg(feature = "native-script-replication")]

use acacia_app::App;
use acacia_ecs::{ComponentTypeId, Entity, World, WorldAccess};
use acacia_net::{
    authority::NetworkOwner,
    core::net::ConnectionId,
    network_methods,
    replication::{
        EcsIrReplicationPlugin, EcsIrReplicationStatus, NetworkEntityMappings,
        NetworkScriptCommands, ReplicationBridgeRole, ReplicationBridgeSession,
        script::NativeScriptReplication,
    },
    rpc::{ScriptRpcContext, ScriptRpcInbox, generated::method_id, wire::EntityRef},
};
use acacia_script_rs::{
    NativeScriptRegistry, ScriptCtx, access::ResourceAccessRegistry, attach_pending_native_scripts,
    install_native_script_teardown_observer, lifecycle::NativeScriptStates, read_component,
    register_script_components, script,
};
use std::sync::Arc;
use {
    acacia_script_fields::PendingScriptFields,
    acacia_scripting_core::{
        ScriptTypeId,
        script_commands::{DeferredWorldScope, flush_core_commands},
    },
};

const PEER: ConnectionId = ConnectionId(7);
const SCRIPT: &str = concat!(env!("CARGO_CRATE_NAME"), "::Player");
const GOLDEN: &[u8] = &[
    255, 255, 255, 255, 255, 255, 255, 255, 255, 1, 2, 8, 9, 2, 1, 254, 255, 255, 255, 15,
];

#[script(network_contract = "Game.Player")]
#[derive(Clone, Default)]
struct Player {
    #[field]
    #[replicated(predict)]
    number: u64,
    #[field]
    #[replicated]
    authority_updates: u64,
    phases: Vec<acacia_net::rpc::ScriptRpcPhase>,
    calls: u32,
    context: Option<ScriptRpcContext>,
    values: Vec<u8>,
    deltas: Vec<i32>,
    notice: u32,
    acknowledgment: Option<Result<(), acacia_net::rpc::ScriptRpcError>>,
    repeated_acknowledgment: Option<Result<(), acacia_net::rpc::ScriptRpcError>>,
    aimed: Option<EntityRef>,
    marked: Vec<EntityRef>,
}

#[network_methods]
impl Player {
    #[server_rpc(name = "Apply")]
    fn apply(
        &mut self,
        _ctx: &mut ScriptCtx<'_>,
        context: ScriptRpcContext,
        number: u64,
        values: Vec<u8>,
        deltas: Vec<i32>,
    ) {
        self.calls += 1;
        self.number = number;
        self.context = Some(context);
        self.values = values;
        self.deltas = deltas;
    }

    #[server_rpc(name = "Fail")]
    fn fail(&mut self, ctx: &mut ScriptCtx<'_>) {
        use acacia_net::replication::NetworkScriptExt;
        ctx.acknowledge_network_input().unwrap();
        ctx.destroy(ctx.entity());
        panic!("native RPC callback failure");
    }

    #[server_rpc(name = "Input")]
    fn input(&mut self, ctx: &mut ScriptCtx<'_>, number: u64) {
        use acacia_net::replication::NetworkScriptExt;
        self.number = number;
        self.acknowledgment = Some(ctx.acknowledge_network_input());
        self.repeated_acknowledgment = Some(ctx.acknowledge_network_input());
    }

    #[server_rpc(name = "PredictedInput", predict)]
    fn predicted_input(&mut self, _ctx: &mut ScriptCtx<'_>, number: u64) {
        self.number = number;
        self.calls += 1;
    }

    #[server_rpc(name = "Step", predict)]
    fn step(&mut self, ctx: &mut ScriptCtx<'_>, context: ScriptRpcContext, delta: u64) {
        use acacia_net::rpc::ScriptRpcPhase;
        self.phases.push(context.phase);
        self.number += if context.phase == ScriptRpcPhase::Authority {
            delta.min(3)
        } else {
            delta
        };
        self.authority_updates += 1;
        if context.phase != ScriptRpcPhase::Authority {
            ctx.destroy(ctx.entity());
        }
    }

    #[client_rpc(name = "Notice", target = "single")]
    fn notice(&mut self, _ctx: &mut ScriptCtx<'_>, notice: u32) {
        self.notice = notice;
    }

    #[server_rpc(name = "Aim")]
    fn aim(&mut self, _ctx: &mut ScriptCtx<'_>, target: EntityRef) {
        self.aimed = Some(target);
    }

    #[client_rpc(name = "Mark")]
    fn mark(&mut self, _ctx: &mut ScriptCtx<'_>, targets: Vec<EntityRef>) {
        self.marked = targets;
    }
}

#[script(network_contract = "Game.RpcOnly")]
#[derive(Clone, Default)]
struct RpcOnly {
    received: u32,
}

#[network_methods]
impl RpcOnly {
    #[server_rpc]
    fn ping(&mut self, _ctx: &mut ScriptCtx<'_>, value: u32) {
        self.received = value;
    }
}

struct Fixture {
    app: App,
    registry: Arc<NativeScriptRegistry>,
    component: ComponentTypeId,
}

impl Fixture {
    fn new(role: ReplicationBridgeRole) -> Self {
        let mut world = World::new();
        PendingScriptFields::register(&mut world);
        world.register_component::<NetworkOwner>("NetworkOwner");
        let mut resources = ResourceAccessRegistry::new();
        resources.register::<NativeScriptReplication>();
        resources.register::<NativeScriptStates>();
        resources.register::<ReplicationBridgeSession>();
        resources.register::<NetworkScriptCommands>();
        resources.register::<ScriptRpcInbox>();
        resources.register::<ScriptRpcContext>();
        resources.register::<acacia_net::rpc::ScriptRpcExecution>();
        resources.register::<acacia_net::replication::ScriptInputProgress>();
        resources.register::<EcsIrReplicationStatus>();
        resources.register::<acacia_net::replication::NetworkEntityRegistry>();
        resources.register::<NetworkEntityMappings>();
        #[cfg(feature = "interest")]
        resources.register::<acacia_net::interest::InterestTracker>();
        let mut registry = NativeScriptRegistry::new();
        registry.set_resource_access(resources);
        registry.register_linked(None).unwrap();
        register_script_components(&mut world, &mut registry).unwrap();
        let component = registry
            .get(ScriptTypeId::from_name(SCRIPT))
            .unwrap()
            .component_type_id()
            .unwrap();
        let registry = Arc::new(registry);
        install_native_script_teardown_observer(&mut world, registry.clone());
        world.insert_resource(NativeScriptReplication::new(registry.clone()).unwrap());
        let mut app = App::new();
        app.world = world;
        app.add_plugin(EcsIrReplicationPlugin);
        app.world
            .insert_resource(acacia_script_time::time::TimeResource {
                fixed_tick_count: 300,
                fixed_elapsed: 5.0,
                ..Default::default()
            });
        let bridge = app.world.resource::<ReplicationBridgeSession>();
        bridge.transition(role, 1).unwrap();
        if role == ReplicationBridgeRole::Client {
            bridge.bind_local_client(Some(PEER)).unwrap();
        }
        bridge.connect_peer(PEER).unwrap();
        drop(bridge);
        Self {
            app,
            registry,
            component,
        }
    }

    fn spawn(&mut self) -> Entity {
        let entity = self.app.world.spawn();
        let mut pending = PendingScriptFields::default();
        pending.scripts.insert(
            SCRIPT.into(),
            acacia_binary::binary_value::encode_table(&Default::default()).unwrap(),
        );
        self.app.world.add_component(entity, pending);
        self.app.world.add_component(entity, NetworkOwner(PEER));
        let report = attach_pending_native_scripts(&mut self.app.world, &self.registry);
        assert!(report.failures.is_empty(), "{:?}", report.failures);
        assert_eq!(report.attached, 1);
        entity
    }

    fn read(&self, entity: Entity) -> Player {
        read_component::<Player>(
            WorldAccess::from_shared(&self.app.world),
            entity,
            self.component,
        )
        .unwrap()
        .clone()
    }

    /// Put this peer in fixed step `step`: the calls it sends take the step's
    /// low 32 bits as input tick. Without a fixed step schedule the count
    /// lives in the peer's clock.
    fn at_fixed_step(&mut self, step: u64) {
        let world = &mut self.app.world;
        if let Some(fixed) = world.get_resource_mut::<acacia_ecs::FixedTimestep>() {
            fixed.tick_count = step;
            return;
        }
        world
            .resource_mut::<acacia_script_time::time::TimeResource>()
            .fixed_tick_count = step;
    }

    fn send(&mut self, entity: Entity, commit: bool, send: impl FnOnce(&ScriptCtx<'_>)) {
        let seams = self.registry.seams();
        let mut scope = DeferredWorldScope::enter(&mut self.app.world);
        {
            let ctx = ScriptCtx::new(
                entity,
                0.0,
                0.0,
                0.0,
                WorldAccess::from_shared(scope.world()),
                &seams,
            );
            send(&ctx);
        }
        if commit {
            scope.commit();
        } else {
            drop(scope);
        }
        flush_core_commands(&mut self.app.world);
    }
}

fn transfer(source: &Fixture, target: &Fixture) {
    let source = source.app.world.resource::<ReplicationBridgeSession>();
    let target = target.app.world.resource::<ReplicationBridgeSession>();
    while let Some(length) = source.next_outbound_len().unwrap() {
        let mut bytes = vec![0; length];
        let lease = source.lease_outbound_into(&mut bytes).unwrap().unwrap();
        target.push_inbound(lease.peer, &bytes).unwrap();
        source.complete_outbound(lease.id, true).unwrap();
    }
}

fn pump(server: &mut Fixture, client: &mut Fixture) {
    for _ in 0..8 {
        server.app.update();
        transfer(server, client);
        client.app.update();
        let attached = attach_pending_native_scripts(&mut client.app.world, &client.registry);
        assert!(attached.failures.is_empty());
        transfer(client, server);
    }
}

fn ready_pair() -> (Fixture, Fixture, Entity, Entity) {
    let mut server = Fixture::new(ReplicationBridgeRole::Server);
    let mut client = Fixture::new(ReplicationBridgeRole::Client);
    let entity = server.spawn();
    pump(&mut server, &mut client);
    for side in [&server, &client] {
        assert!(
            side.app
                .world
                .resource::<EcsIrReplicationStatus>()
                .peer_ready(PEER)
        );
    }
    let replica = client
        .app
        .world
        .resource::<NetworkEntityMappings>()
        .pairs(PEER)[0]
        .1;
    (server, client, entity, replica)
}

#[test]
fn generated_rpc_metadata_and_postcard_arguments_match_the_managed_contract() {
    use acacia_script_rs::rpc::ScriptRpcMethods;
    let method = Player::rpc_methods()
        .iter()
        .find(|method| method.id == method_id("Game.Player::Apply"))
        .unwrap();
    assert_eq!(
        method.signature,
        method_id("acacia.rpc:u64,seq<u8>,seq<i32>")
    );
    assert_eq!(method.script_type, ScriptTypeId::from_name(SCRIPT).0);
    let mut bytes = Vec::new();
    acacia_net::core::codec::encode_bounded_into_str(
        &(u64::MAX, vec![8_u8, 9], vec![-1_i32, i32::MAX]),
        &mut bytes,
    )
    .unwrap();
    assert_eq!(bytes, GOLDEN);
}

#[test]
fn generated_native_sender_dispatches_live_instances_and_replicates_result() {
    let (mut server, mut client, entity, replica) = ready_pair();
    client.at_fixed_step(u64::from(u32::MAX));
    client.send(replica, true, |ctx| {
        Player::send_apply(ctx, u64::MAX, vec![8, 9], vec![-1, i32::MAX]).unwrap();
    });
    pump(&mut server, &mut client);
    let received = server.read(entity);
    assert_eq!(received.calls, 1);
    assert_eq!(received.number, u64::MAX);
    assert_eq!(received.values, [8, 9]);
    assert_eq!(received.deltas, [-1, i32::MAX]);
    let context = received.context.unwrap();
    assert_eq!(context.sender, PEER);
    assert_eq!(context.entity, entity);
    assert_eq!(context.input_tick, u32::MAX);
    assert_eq!(client.read(replica).number, u64::MAX);
    assert_eq!(client.read(replica).calls, 0);
    server.send(entity, true, |ctx| {
        Player::send_notice(ctx, 42, PEER).unwrap()
    });
    pump(&mut server, &mut client);
    assert_eq!(client.read(replica).notice, 42);
}

#[test]
fn cancelled_callback_sends_and_panicking_rpc_commands_do_not_escape() {
    let (mut server, mut client, entity, replica) = ready_pair();
    client.send(replica, false, |ctx| {
        Player::send_apply(ctx, 99, vec![], vec![]).unwrap()
    });
    pump(&mut server, &mut client);
    assert_eq!(server.read(entity).calls, 0);
    client.send(replica, true, |ctx| Player::send_fail(ctx).unwrap());
    pump(&mut server, &mut client);
    assert!(server.app.world.is_alive(entity));
    client.send(replica, true, |ctx| {
        Player::send_apply(ctx, 11, vec![], vec![]).unwrap()
    });
    pump(&mut server, &mut client);
    assert_eq!(server.read(entity).number, 11);
}

#[test]
fn malformed_arguments_are_rejected_before_the_native_handler_runs() {
    let (mut server, mut client, entity, replica) = ready_pair();
    for payload in [
        vec![1, 0, 0, 99],
        vec![1, 255, 255, 255, 255, 7],
        vec![1, 0, 255, 255, 255, 255, 7],
    ] {
        acacia_net::rpc::queue_script_rpc(
            &mut client.app.world,
            replica,
            method_id("Game.Player::Apply"),
            None,
            &payload,
        )
        .unwrap();
        pump(&mut server, &mut client);
        assert_eq!(server.read(entity).calls, 0);
    }
}

#[test]
fn rpc_only_script_spawns_and_dispatches_without_dummy_replicated_fields() {
    let mut server = Fixture::new(ReplicationBridgeRole::Server);
    let mut client = Fixture::new(ReplicationBridgeRole::Client);
    let entity = server.app.world.spawn();
    let name = concat!(env!("CARGO_CRATE_NAME"), "::RpcOnly");
    let mut pending = PendingScriptFields::default();
    pending.scripts.insert(
        name.into(),
        acacia_binary::binary_value::encode_table(&Default::default()).unwrap(),
    );
    server.app.world.add_component(entity, pending);
    server.app.world.add_component(entity, NetworkOwner(PEER));
    let attached = attach_pending_native_scripts(&mut server.app.world, &server.registry);
    assert_eq!(attached.attached, 1);
    pump(&mut server, &mut client);
    assert!(
        client
            .app
            .world
            .resource::<EcsIrReplicationStatus>()
            .peer_ready(PEER)
    );
    let replica = client
        .app
        .world
        .resource::<NetworkEntityMappings>()
        .pairs(PEER)[0]
        .1;
    client.send(replica, true, |ctx| RpcOnly::send_ping(ctx, 55).unwrap());
    pump(&mut server, &mut client);
    let component = server
        .registry
        .get(ScriptTypeId::from_name(name))
        .unwrap()
        .component_type_id()
        .unwrap();
    assert_eq!(
        read_component::<RpcOnly>(
            WorldAccess::from_shared(&server.app.world),
            entity,
            component
        )
        .unwrap()
        .received,
        55
    );
}

#[test]
fn generated_senders_reject_invalid_role_readiness_and_interest_before_commit() {
    use acacia_net::rpc::ScriptRpcError;
    let (mut server, mut client, entity, replica) = ready_pair();
    server.send(entity, true, |ctx| {
        assert_eq!(
            Player::send_apply(ctx, 1, vec![], vec![]),
            Err(ScriptRpcError::WrongDirection)
        );
    });
    client
        .app
        .world
        .insert_resource(EcsIrReplicationStatus::default());
    client.send(replica, true, |ctx| {
        assert_eq!(
            Player::send_apply(ctx, 1, vec![], vec![]),
            Err(ScriptRpcError::PeerNotReady)
        );
    });
    #[cfg(feature = "interest")]
    {
        server
            .app
            .world
            .insert_resource(acacia_net::interest::InterestTracker::new(
                Default::default(),
            ));
        server.send(entity, true, |ctx| {
            assert_eq!(
                Player::send_notice(ctx, 1, PEER),
                Err(ScriptRpcError::EntityNotVisible)
            );
        });
    }
    assert_eq!(server.read(entity).calls, 0);
}

#[test]
fn generated_senders_share_capacity_with_deferred_and_outbound_calls() {
    use acacia_net::rpc::ScriptRpcError;
    let (_, mut client, _, replica) = ready_pair();
    for commit in [false, true] {
        client.send(replica, commit, |ctx| {
            for _ in 0..1024 {
                Player::send_apply(ctx, 1, vec![], vec![]).unwrap();
            }
            assert_eq!(
                Player::send_apply(ctx, 1, vec![], vec![]),
                Err(ScriptRpcError::Capacity)
            );
        });
    }
    client.send(replica, true, |ctx| {
        assert_eq!(
            Player::send_apply(ctx, 1, vec![], vec![]),
            Err(ScriptRpcError::Capacity)
        );
    });
}

#[path = "native_script_rpc/input.rs"]
mod input;
#[path = "native_script_rpc/transport.rs"]
mod transport;

#[path = "native_script_rpc/prediction.rs"]
mod prediction;

#[path = "native_script_rpc/interpolation.rs"]
mod interpolation;

#[path = "native_script_rpc/wire.rs"]
mod wire;

#[path = "native_script_rpc/entity_ref.rs"]
mod entity_ref;

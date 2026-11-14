use super::*;
#[path = "entity_ref.rs"]
mod entity_ref;
#[path = "interpolation.rs"]
mod interpolation;
#[path = "orders.rs"]
mod orders;
use acacia_app::App;
use acacia_ecs::WorldAccess;
use acacia_net::core::transport::loopback::LoopbackFabric;
use acacia_net::replication::{
    EcsIrReplicationPlugin, EcsIrReplicationStatus, NetworkEntityRegistry,
};
use acacia_net::rpc::wire::EntityRef;
use acacia_net::{NetPlugin, NetworkSession, TransportConfig};
use acacia_script_rs::rpc::ScriptRpcMethods;
use acacia_script_rs::{NativeScriptRegistry, ScriptCtx, script};
use std::sync::Arc;
use std::time::Duration;

#[script(network_contract = "Acacia.Test.Actor")]
#[allow(non_snake_case)]
#[derive(Clone, Default)]
struct ActorMirror {
    #[replicated(predict)]
    Health: i32,
    #[replicated(predict, interpolate)]
    Position: f32,
}

#[acacia_net::network_methods]
impl ActorMirror {
    #[server_rpc(name = "ApplyInput", predict)]
    fn apply_input(
        &mut self,
        _ctx: &mut ScriptCtx<'_>,
        context: acacia_net::rpc::ScriptRpcContext,
        health: i32,
    ) {
        self.Health = if context.phase == acacia_net::rpc::ScriptRpcPhase::Authority {
            health.min(60)
        } else {
            health
        };
    }

    #[server_rpc(name = "Target")]
    fn target(&mut self, _ctx: &mut ScriptCtx<'_>, target: EntityRef) {
        entity_ref::receive(target);
    }

    #[client_rpc(name = "ShowTarget")]
    fn show_target(&mut self, _ctx: &mut ScriptCtx<'_>, target: EntityRef) {
        entity_ref::receive(target);
    }

    #[server_rpc(name = "Command")]
    fn command(&mut self, _ctx: &mut ScriptCtx<'_>, order: orders::Order) {
        orders::receive(order);
    }

    #[client_rpc(name = "Echo")]
    fn echo(&mut self, _ctx: &mut ScriptCtx<'_>, order: orders::Order) {
        orders::receive(order);
    }
}

fn rust_client() -> (App, Arc<NativeScriptRegistry>) {
    let mut client = App::new();
    let mut registry = NativeScriptRegistry::new();
    let mut resources = acacia_script_rs::access::ResourceAccessRegistry::new();
    resources.register::<acacia_net::rpc::ScriptRpcContext>();
    resources.register::<NetworkEntityRegistry>();
    resources.register::<acacia_net::replication::NetworkEntityMappings>();
    registry.set_resource_access(resources);
    registry.register_linked(None).unwrap();
    acacia_script_rs::register_script_components(&mut client.world, &mut registry).unwrap();
    let registry = Arc::new(registry);
    acacia_script_rs::install_native_script_teardown_observer(&mut client.world, registry.clone());
    client.world.insert_resource(
        acacia_net::replication::script::NativeScriptReplication::new(registry.clone()).unwrap(),
    );
    client.add_plugin(EcsIrReplicationPlugin);
    (client, registry)
}

/// Put the app in fixed step `step`, the step its sends take as input tick.
/// An app without a fixed step schedule keeps its step count in its clock.
fn at_fixed_step(app: &mut App, step: u64) {
    use acacia_scripting_core::time::TimeResource;
    if let Some(fixed) = app.world.get_resource_mut::<acacia_ecs::FixedTimestep>() {
        fixed.tick_count = step;
        return;
    }
    if app.world.get_resource::<TimeResource>().is_none() {
        app.world.insert_resource(TimeResource::default());
    }
    app.world.resource_mut::<TimeResource>().fixed_tick_count = step;
}

fn pump(server: &mut App, client: &mut App, registry: &NativeScriptRegistry) {
    for _ in 0..24 {
        server.update();
        client.update();
        let report = acacia_script_rs::attach_pending_native_scripts(&mut client.world, registry);
        assert!(report.failures.is_empty(), "{:?}", report.failures);
    }
}

pub(super) fn verify_compiled_input_rpc(source: &mut World, probe: &Probe) {
    let entity = source.spawn();
    let handle = attach(source, entity, probe);
    let (mut client, registry) = rust_client();
    let mut server = App::new();
    server.world = std::mem::take(source);
    server.add_exclusive_system(acacia_ecs::Phase::Update, |world| {
        script_update(world, 0.016)
    });
    server.add_plugin(EcsIrReplicationPlugin);
    server
        .world
        .resource::<ReplicationBridgeSession>()
        .transition(ReplicationBridgeRole::Offline, 2)
        .unwrap();
    let fabric = LoopbackFabric::new();
    for (app, port) in [(&mut server, 7301), (&mut client, 7302)] {
        app.add_plugin(
            NetPlugin::new()
                .transport(TransportConfig::Loopback {
                    fabric: fabric.clone(),
                    local: ([127, 0, 0, 1], port).into(),
                })
                .same_thread(),
        );
    }
    let address = ([127, 0, 0, 1], 7301).into();
    server
        .world
        .resource::<NetworkSession>()
        .start_server(address)
        .unwrap();
    server.update();
    client
        .world
        .resource::<NetworkSession>()
        .start_client(address)
        .unwrap();
    pump(&mut server, &mut client, &registry);
    let peer = server.world.resource::<NetworkSession>().connections()[0];
    let upstream = client.world.resource::<NetworkSession>().connections()[0];
    for (app, peer) in [(&server, peer), (&client, upstream)] {
        let status = app.world.resource::<EcsIrReplicationStatus>();
        assert!(status.peer_ready(peer), "{status:?}");
    }
    acacia_net::replication::set_network_owner(&mut server.world, entity, Some(peer)).unwrap();
    pump(&mut server, &mut client, &registry);
    let id = server
        .world
        .resource::<NetworkEntityRegistry>()
        .id_for(entity)
        .unwrap();
    let replica = client
        .world
        .resource::<NetworkEntityMappings>()
        .resolve_inbound(upstream, id)
        .unwrap()
        .unwrap();
    // Every Rust argument list names the layout the C# generator names.
    for method in ActorMirror::rpc_methods() {
        let metadata = server
            .world
            .resource::<acacia_net::rpc::ScriptRpcInbox>()
            .method(method.id)
            .unwrap();
        assert_ne!(metadata.script_type, method.script_type);
        assert_eq!(metadata.signature, method.signature, "{method:?}");
    }
    let method = ActorMirror::rpc_methods()[0];
    let component = registry
        .get(ScriptTypeId(method.script_type))
        .unwrap()
        .component_type_id()
        .unwrap();
    let mut previous_snapshot = 0;
    for step in [u64::from(u32::MAX), 1 << 32] {
        let input = step as u32;
        at_fixed_step(&mut client, step);
        let mut bytes = Vec::new();
        acacia_net::core::codec::encode_bounded_into_str(&(55_i32,), &mut bytes).unwrap();
        acacia_net::rpc::queue_script_rpc(&mut client.world, replica, method.id, None, &bytes)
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
    entity_ref::managed_server(
        &mut server,
        &mut client,
        &registry,
        probe,
        (entity, replica),
        handle,
    );
    interpolation::managed_server(
        &mut server,
        &mut client,
        &registry,
        probe,
        (entity, replica),
        handle,
    );
    orders::managed_server(&mut server, &mut client, &registry, probe, replica, handle);
    for app in [&client, &server] {
        app.world
            .resource::<NetworkSession>()
            .stop_and_wait(Duration::from_secs(1))
            .unwrap();
    }
    for _ in 0..4 {
        server.update();
        client.update();
    }
    {
        enter_world(&mut server.world, |scope| {
            scope.with_mut(|world| world.despawn(entity));
        })
        .expect("no world is bound");
    }
    verify_compiled_client_prediction(&mut client, &mut server, &registry, probe);
    *source = server.world;
    enter_world(source, |scope| {
        scope.with_mut(|world| assert_eq!(world.alive_count(), 0));
    })
    .expect("no world is bound");
}

fn verify_compiled_client_prediction(
    server: &mut App,
    client: &mut App,
    registry: &NativeScriptRegistry,
    probe: &Probe,
) {
    server
        .world
        .insert_resource(acacia_scripting_core::time::TimeResource {
            fixed_tick_count: 400,
            fixed_elapsed: 5.0,
            ..Default::default()
        });
    let address = ([127, 0, 0, 1], 7302).into();
    server
        .world
        .resource::<NetworkSession>()
        .start_server(address)
        .unwrap();
    server.update();
    client
        .world
        .resource::<NetworkSession>()
        .start_client(address)
        .unwrap();
    for _ in 0..24 {
        server.update();
        client.update();
    }
    let peer = server.world.resource::<NetworkSession>().connections()[0];
    let upstream = client.world.resource::<NetworkSession>().connections()[0];
    let method = ActorMirror::rpc_methods()[0];
    let entry = registry.get(ScriptTypeId(method.script_type)).unwrap();
    let entity = server.world.spawn();
    let mut pending = acacia_scripting_core::PendingScriptFields::default();
    pending.scripts.insert(
        entry.name().as_str().to_owned(),
        acacia_binary::binary_value::encode_table(&Default::default()).unwrap(),
    );
    server.world.add_component(entity, pending);
    let report = acacia_script_rs::attach_pending_native_scripts(&mut server.world, registry);
    assert_eq!(report.attached, 1);
    assert!(report.failures.is_empty());
    acacia_net::replication::set_network_owner(&mut server.world, entity, Some(peer)).unwrap();
    for _ in 0..24 {
        server.update();
        client.update();
    }
    let id = server
        .world
        .resource::<NetworkEntityRegistry>()
        .id_for(entity)
        .unwrap();
    let replica = client
        .world
        .resource::<NetworkEntityMappings>()
        .resolve_inbound(upstream, id)
        .unwrap()
        .unwrap();
    let handle = attach(&mut client.world, replica, probe);
    let managed_type = managed_script_type_id(ACTOR).0;
    for (step, predicted, authoritative) in [(u64::from(u32::MAX), 100, 60), (1 << 32, 52, 52)] {
        let tick = step as u32;
        at_fixed_step(client, step);
        {
            let mut scope = acacia_scripting_core::script_commands::DeferredWorldScope::enter(
                &mut client.world,
            );
            enter_world(scope.world(), |_| {
                assert_eq!((probe.send_input)(handle, predicted), 0);
            })
            .expect("no world is bound");
            scope.commit();
            acacia_scripting_core::script_commands::flush_core_commands(&mut client.world);
        }
        client.update();
        {
            enter_world(&mut client.world, |_| {
                assert_eq!((probe.verify_input)(handle, predicted, 1), 0);
            })
            .expect("no world is bound");
        }
        for _ in 0..24 {
            server.update();
            client.update();
        }
        let component = entry.component_type_id().unwrap();
        let actor = acacia_script_rs::read_component::<ActorMirror>(
            WorldAccess::from_shared(&server.world),
            entity,
            component,
        )
        .unwrap();
        assert_eq!(actor.Health, authoritative);
        let ack = acacia_net::replication::network_input_ack(&client.world, replica, managed_type)
            .expect("C# client must receive the Rust authority input receipt");
        assert_eq!(ack.sequence.0, tick);
        assert_eq!(ack.server_tick, 400);
        {
            enter_world(&mut client.world, |_| {
                assert_eq!((probe.verify_input)(handle, authoritative, 1), 0);
            })
            .expect("no world is bound");
        }
    }
    entity_ref::managed_client(server, client, probe, (entity, replica), handle);
    interpolation::managed_client(server, client, registry, probe, (entity, replica), handle);
    for app in [&*client, &*server] {
        app.world
            .resource::<NetworkSession>()
            .stop_and_wait(Duration::from_secs(1))
            .unwrap();
    }
    for _ in 0..4 {
        server.update();
        client.update();
    }
    assert!(!client.world.is_alive(replica));
    assert_eq!(client.world.alive_count(), 0);
    server.world.despawn(entity);
}

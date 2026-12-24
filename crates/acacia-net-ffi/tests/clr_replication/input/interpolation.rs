use super::*;
use acacia_app::Time;
use acacia_app::engine::TimeState;
use acacia_net::replication::{network_time, set_network_owner};

fn position(app: &App, entity: Entity, registry: &NativeScriptRegistry) -> f32 {
    let component = registry
        .get(ScriptTypeId::from_raw_unchecked(
            ActorMirror::rpc_methods()[0].script_type,
        ))
        .unwrap()
        .component_type_id()
        .unwrap();
    acacia_script_host::access::read_component::<ActorMirror>(WorldAccess::from_shared(&app.world), entity, component)
        .unwrap()
        .Position
}

pub(super) fn managed_server(
    server: &mut App,
    client: &mut App,
    registry: &NativeScriptRegistry,
    probe: &Probe,
    entities: (Entity, Entity),
    handle: u64,
) {
    let (entity, replica) = entities;
    let peer = server.world.resource::<NetSession>().connections()[0];
    let upstream = client.world.resource::<NetSession>().connections()[0];
    assert!(network_time(&client.world, upstream).is_some());
    set_network_owner(&mut server.world, entity, None).unwrap();
    pump(server, client, registry);
    assert_eq!(position(client, replica, registry), 0.0);
    TimeState::of_mut(&mut server.world.resource_mut::<Time>()).set_fixed_elapsed_secs(500.0);
    {
        enter_world(&mut server.world, |_| {
            assert_eq!((probe.set_position)(handle, 20.0), 0);
        })
        .expect("no world is bound");
    }
    pump(server, client, registry);
    let rendered = position(client, replica, registry);
    assert!((0.0..20.0).contains(&rendered), "Rust observer position: {rendered}");
    set_network_owner(&mut server.world, entity, Some(peer)).unwrap();
    pump(server, client, registry);
    assert_eq!(position(client, replica, registry), 20.0);
}

pub(super) fn managed_client(
    server: &mut App,
    client: &mut App,
    registry: &NativeScriptRegistry,
    probe: &Probe,
    entities: (Entity, Entity),
    handle: u64,
) {
    let (entity, _replica) = entities;
    let peer = server.world.resource::<NetSession>().connections()[0];
    let upstream = client.world.resource::<NetSession>().connections()[0];
    assert!(network_time(&client.world, upstream).is_some());
    set_network_owner(&mut server.world, entity, None).unwrap();
    for _ in 0..24 {
        server.update();
        client.update();
    }
    let component = registry
        .get(ScriptTypeId::from_raw_unchecked(
            ActorMirror::rpc_methods()[0].script_type,
        ))
        .unwrap()
        .component_type_id()
        .unwrap();
    let mut actor = acacia_script_host::access::read_component::<ActorMirror>(
        WorldAccess::from_shared(&server.world),
        entity,
        component,
    )
    .unwrap()
    .clone();
    actor.Position = 20.0;
    server
        .world
        .add_boxed_component_by_id(entity, component, Box::new(actor))
        .unwrap();
    TimeState::of_mut(&mut server.world.resource_mut::<Time>()).set_fixed_elapsed_secs(500.0);
    for _ in 0..24 {
        server.update();
        client.update();
    }
    {
        enter_world(&mut client.world, |_| {
            assert_eq!((probe.verify_position)(handle, 0.0, 19.99), 0);
        })
        .expect("no world is bound");
    }
    set_network_owner(&mut server.world, entity, Some(peer)).unwrap();
    for _ in 0..24 {
        server.update();
        client.update();
    }
    {
        enter_world(&mut client.world, |_| {
            assert_eq!((probe.verify_position)(handle, 20.0, 20.0), 0);
        })
        .expect("no world is bound");
    }
}

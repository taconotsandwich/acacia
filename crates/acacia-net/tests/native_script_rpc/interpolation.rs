use super::*;
use acacia_app::Time;
use acacia_app::engine::TimeState;
use acacia_net::interpolation::InterpolationConfig;
use acacia_net::replication::{network_time, set_network_owner};

const MOTION: &str = concat!(env!("CARGO_CRATE_NAME"), "::Motion");

#[script(network_contract = "Game.Motion")]
#[derive(Clone, Default)]
struct Motion {
    #[field]
    #[replicated(interpolate)]
    position: f32,
    #[field]
    #[replicated(predict, interpolate)]
    predicted_position: f32,
    #[field]
    #[replicated]
    health: i32,
    local_calls: u32,
}

fn component(fixture: &Fixture) -> ComponentTypeId {
    fixture
        .registry
        .get(ScriptTypeId::from_name(MOTION))
        .unwrap()
        .component_type_id()
        .unwrap()
}

fn read(fixture: &Fixture, entity: Entity) -> Motion {
    read_component::<Motion>(WorldAccess::from_shared(&fixture.app.world), entity, component(fixture))
        .unwrap()
        .clone()
}

fn write(fixture: &mut Fixture, entity: Entity, state: Motion) {
    fixture
        .app
        .world
        .add_boxed_component_by_id(entity, component(fixture), Box::new(state))
        .unwrap();
}

fn pair(owned: bool) -> (Fixture, Fixture, Entity, Entity) {
    let mut server = Fixture::new(SessionRole::Server);
    let mut client = Fixture::new(SessionRole::Client);
    TimeState::of_mut(&mut server.app.world.resource_mut::<Time>()).set_fixed_delta_secs(1.0);
    let entity = server.app.world.spawn();
    let mut pending = PendingScriptFields::default();
    pending.scripts.insert(
        MOTION.into(),
        acacia_binary::binary_value::encode_table(&Default::default()).unwrap(),
    );
    server.app.world.add_component(entity, pending);
    if owned {
        server.app.world.add_component(entity, NetworkOwner(PEER));
    }
    let report = attach_pending_native_scripts(&mut server.app.world, &server.registry);
    assert!(report.failures.is_empty(), "{:?}", report.failures);
    assert_eq!(report.attached, 1);
    pump(&mut server, &mut client);
    assert!(network_time(&client.app.world, PEER).is_some());
    let replica = client.app.world.resource::<NetworkEntityMappings>().pairs(PEER)[0].1;
    let mut state = read(&client, replica);
    state.local_calls = 71;
    write(&mut client, replica, state);
    (server, client, entity, replica)
}

fn advance(server: &mut Fixture, client: &mut Fixture, entity: Entity) {
    let mut time = server.app.world.resource_mut::<Time>();
    let time_state = TimeState::of_mut(&mut time);
    time_state.set_fixed_elapsed_secs(500.0);
    time_state.set_fixed_tick_count(500);
    write(
        server,
        entity,
        Motion {
            position: 20.0,
            predicted_position: 40.0,
            health: 80,
            local_calls: 99,
        },
    );
    server.app.update();
    transfer(server, client);
    client.app.update();
}

#[test]
fn observer_interpolation_runs_before_scripts_and_keeps_discrete_and_local_fields() {
    let (mut server, mut client, entity, replica) = pair(false);
    advance(&mut server, &mut client, entity);
    let state = read(&client, replica);
    assert_eq!((state.position, state.predicted_position), (0.0, 0.0));
    assert_eq!((state.health, state.local_calls), (80, 71));
    client
        .app
        .world
        .resource_mut::<InterpolationConfig>()
        .interpolation_delay = 0;
    client.app.update();
    let state = read(&client, replica);
    assert!(state.position > 0.0 && state.position < 20.0, "{}", state.position);
    assert!((state.predicted_position - state.position * 2.0).abs() < 0.0001);
    assert_eq!((state.health, state.local_calls), (80, 71));
}

#[test]
fn owner_predicted_fields_stay_authoritative_while_other_fields_interpolate() {
    let (mut server, mut client, entity, replica) = pair(true);
    advance(&mut server, &mut client, entity);
    let state = read(&client, replica);
    assert_eq!((state.position, state.predicted_position), (0.0, 40.0));
    assert_eq!((state.health, state.local_calls), (80, 71));
}

#[test]
fn gaining_ownership_restores_latest_sample_and_discards_observer_history() {
    let (mut server, mut client, entity, replica) = pair(false);
    advance(&mut server, &mut client, entity);
    assert_eq!(read(&client, replica).predicted_position, 0.0);
    set_network_owner(&mut server.app.world, entity, Some(PEER)).unwrap();
    pump(&mut server, &mut client);
    let state = read(&client, replica);
    assert_eq!((state.position, state.predicted_position), (20.0, 40.0));
    assert_eq!(state.local_calls, 71);
}

/// The server changes `health` alone, one tick after `advance`.
fn change_health(server: &mut Fixture, client: &mut Fixture, entity: Entity) {
    let mut time = server.app.world.resource_mut::<Time>();
    let time_state = TimeState::of_mut(&mut time);
    time_state.set_fixed_elapsed_secs(501.0);
    time_state.set_fixed_tick_count(501);
    let mut state = read(server, entity);
    state.health = 81;
    write(server, entity, state);
    server.app.update();
    transfer(server, client);
    client.app.update();
}

#[test]
fn a_change_to_another_field_keeps_the_last_sample_of_a_blended_one() {
    let (mut server, mut client, entity, replica) = pair(false);
    advance(&mut server, &mut client, entity);
    change_health(&mut server, &mut client, entity);
    let state = read(&client, replica);
    assert_eq!((state.position, state.predicted_position), (0.0, 0.0));
    assert_eq!((state.health, state.local_calls), (81, 71));
    set_network_owner(&mut server.app.world, entity, Some(PEER)).unwrap();
    pump(&mut server, &mut client);
    let state = read(&client, replica);
    assert_eq!((state.position, state.predicted_position), (20.0, 40.0));
    assert_eq!((state.health, state.local_calls), (81, 71));
}

#[test]
fn a_change_to_another_field_that_comes_with_ownership_restores_the_last_sample() {
    let (mut server, mut client, entity, replica) = pair(false);
    advance(&mut server, &mut client, entity);
    set_network_owner(&mut server.app.world, entity, Some(PEER)).unwrap();
    change_health(&mut server, &mut client, entity);
    let state = read(&client, replica);
    assert_eq!((state.predicted_position, state.health), (40.0, 81));
}

#[test]
fn a_script_attached_again_does_not_blend_from_the_samples_before() {
    let (mut server, mut client, entity, replica) = pair(false);
    advance(&mut server, &mut client, entity);
    assert_eq!(read(&client, replica).position, 0.0);
    acacia_script_host::teardown::detach_native_script(
        &mut server.app.world,
        &server.registry,
        entity,
        ScriptTypeId::from_name(MOTION),
    )
    .unwrap();
    write(
        &mut server,
        entity,
        Motion {
            position: 100.0,
            predicted_position: 200.0,
            ..Default::default()
        },
    );
    pump(&mut server, &mut client);
    let state = read(&client, replica);
    assert_eq!((state.position, state.predicted_position), (100.0, 200.0));
    assert_eq!((state.health, state.local_calls), (0, 0));
}

#[test]
fn despawn_and_reconnect_do_not_reuse_old_interpolation_samples() {
    let (mut server, mut client, entity, replica) = pair(false);
    advance(&mut server, &mut client, entity);
    server.app.world.despawn(entity);
    pump(&mut server, &mut client);
    assert!(!client.app.world.is_alive(replica));
    client
        .app
        .world
        .resource::<ReplicationBridgeSession>()
        .transition(SessionRole::Offline, 2)
        .unwrap();
    client.app.update();
    client
        .app
        .world
        .resource::<ReplicationBridgeSession>()
        .transition(SessionRole::Client, 3)
        .unwrap();
    client
        .app
        .world
        .resource::<ReplicationBridgeSession>()
        .bind_local_client(Some(PEER))
        .unwrap();
    client
        .app
        .world
        .resource::<ReplicationBridgeSession>()
        .connect_peer(PEER)
        .unwrap();
    server
        .app
        .world
        .resource::<ReplicationBridgeSession>()
        .disconnect_peer(PEER);
    server.app.update();
    server
        .app
        .world
        .resource::<ReplicationBridgeSession>()
        .connect_peer(PEER)
        .unwrap();
    let entity = server.app.world.spawn();
    let mut pending = PendingScriptFields::default();
    pending.scripts.insert(
        MOTION.into(),
        acacia_binary::binary_value::encode_table(&Default::default()).unwrap(),
    );
    server.app.world.add_component(entity, pending);
    assert_eq!(
        attach_pending_native_scripts(&mut server.app.world, &server.registry).attached,
        1
    );
    write(
        &mut server,
        entity,
        Motion {
            position: 100.0,
            predicted_position: 200.0,
            ..Default::default()
        },
    );
    pump(&mut server, &mut client);
    let next = client.app.world.resource::<NetworkEntityMappings>().pairs(PEER)[0].1;
    assert_ne!(next, replica);
    assert_eq!(
        (read(&client, next).position, read(&client, next).predicted_position),
        (100.0, 200.0)
    );
}

use super::support::*;
use acacia_net::SessionRole;
use acacia_net::engine::NetSessionEngine as _;
use acacia_net::engine::{loopback_transport, session_status};

#[test]
fn session_is_inert_and_restart_increments_generation() {
    let fabric = LoopbackFabric::new();
    let mut app = App::new();
    app.add_plugin(
        NetPlugin::new()
            .transport(loopback_transport(fabric.clone(), addr(6101)))
            .same_thread(),
    );

    let initial = session_status(&app.world.resource::<NetSession>());
    assert_eq!(initial.role, SessionRole::Offline);
    assert_eq!(initial.state, SessionState::Stopped);
    assert_eq!(initial.generation.value(), 0);
    let mut probe = fabric.endpoint(addr(6102));
    assert!(acacia_net::core::transport::Transport::connect(&mut probe, addr(6100)).is_err());
    drop(probe);

    app.world
        .resource::<NetSession>()
        .start_authority_at(SessionRole::Server, addr(6100), None)
        .expect("schedule server start");
    assert_eq!(
        session_status(&app.world.resource::<NetSession>()).state,
        SessionState::Starting
    );
    app.run_once();
    let first = session_status(&app.world.resource::<NetSession>());
    assert_eq!(first.role, SessionRole::Server);
    assert_eq!(first.state, SessionState::Listening);
    assert_eq!(first.generation.value(), 1);
    assert!(
        app.world.resource::<NetSession>().bound_endpoints().is_empty(),
        "an in-memory transport has no address"
    );

    assert!(
        app.world
            .resource::<NetSession>()
            .start_client_at(addr(6102), None)
            .is_err()
    );

    app.world.resource::<NetSession>().stop().expect("schedule stop");
    assert_eq!(
        session_status(&app.world.resource::<NetSession>()).state,
        SessionState::Stopping
    );
    app.update();
    let stopped = session_status(&app.world.resource::<NetSession>());
    assert_eq!(stopped.role, SessionRole::Offline);
    assert_eq!(stopped.state, SessionState::Stopped);
    assert_eq!(stopped.generation, first.generation);

    app.world
        .resource::<NetSession>()
        .start_authority_at(SessionRole::Host, addr(6100), None)
        .expect("schedule host restart");
    app.update();
    let second = session_status(&app.world.resource::<NetSession>());
    assert_eq!(second.role, SessionRole::Host);
    assert_eq!(second.state, SessionState::Listening);
    assert_eq!(second.generation.value(), 2);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn same_thread_stop_and_wait_accepts_an_already_stopped_session() {
    let fabric = LoopbackFabric::new();
    let mut app = App::new();
    app.add_plugin(
        NetPlugin::new()
            .transport(loopback_transport(fabric, addr(6103)))
            .same_thread(),
    );

    let net = app.world.resource::<NetSession>();
    assert_eq!(session_status(&net).state, SessionState::Stopped);
    net.stop_and_wait(Duration::ZERO)
        .expect("an already-stopped session is complete");
    assert_eq!(session_status(&net).state, SessionState::Stopped);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn same_thread_stop_and_wait_allows_immediate_loopback_restart() {
    let fabric = LoopbackFabric::new();
    let mut app = App::new();
    app.add_plugin(
        NetPlugin::new()
            .transport(loopback_transport(fabric, addr(6105)))
            .same_thread(),
    );

    app.world
        .resource::<NetSession>()
        .start_authority_at(SessionRole::Server, addr(6104), None)
        .expect("schedule server start");
    app.update();
    assert_eq!(
        session_status(&app.world.resource::<NetSession>()).state,
        SessionState::Listening
    );

    app.world
        .resource::<NetSession>()
        .stop_and_wait(Duration::ZERO)
        .expect("same-thread stop completes in one pump");
    assert_eq!(
        session_status(&app.world.resource::<NetSession>()).state,
        SessionState::Stopped
    );

    app.world
        .resource::<NetSession>()
        .start_authority_at(SessionRole::Host, addr(6104), None)
        .expect("immediate host restart");
    app.update();
    let restarted = session_status(&app.world.resource::<NetSession>());
    assert_eq!(restarted.role, SessionRole::Host);
    assert_eq!(restarted.state, SessionState::Listening);
    assert_eq!(restarted.generation.value(), 2);
}

#[test]
fn blocking_stop_allows_immediate_background_driver_restart() {
    let fabric = LoopbackFabric::new();
    let mut app = App::new();
    app.add_plugin(NetPlugin::new().transport(loopback_transport(fabric, addr(6111))));

    let net = app.world.resource::<NetSession>();
    net.start_authority_at(SessionRole::Server, addr(6110), None)
        .expect("server start");
    let deadline = std::time::Instant::now() + Duration::from_secs(1);
    while session_status(&net).state != SessionState::Listening {
        assert!(std::time::Instant::now() < deadline, "server did not start");
        std::thread::sleep(Duration::from_millis(1));
    }

    net.stop_and_wait(Duration::from_secs(1)).expect("bounded stop");
    assert_eq!(session_status(&net).state, SessionState::Stopped);
    net.start_authority_at(SessionRole::Host, addr(6110), None)
        .expect("immediate restart");
    let deadline = std::time::Instant::now() + Duration::from_secs(1);
    while session_status(&net).state != SessionState::Listening {
        assert!(std::time::Instant::now() < deadline, "host did not restart");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(session_status(&net).role, SessionRole::Host);
}

#[test]
fn client_upstream_disconnect_returns_session_to_stopped() {
    let fabric = LoopbackFabric::new();
    let mut server = App::new();
    server.add_plugin(
        NetPlugin::new()
            .transport(loopback_transport(fabric.clone(), addr(6200)))
            .same_thread(),
    );
    server
        .world
        .resource::<NetSession>()
        .start_authority_at(SessionRole::Server, addr(6200), None)
        .unwrap();

    let mut client = App::new();
    client.add_plugin(
        NetPlugin::new()
            .transport(loopback_transport(fabric, addr(6201)))
            .same_thread(),
    );
    client
        .world
        .resource::<NetSession>()
        .start_client_at(addr(6200), None)
        .unwrap();

    for _ in 0..4 {
        server.update();
        client.update();
    }
    assert_eq!(
        session_status(&client.world.resource::<NetSession>()).state,
        SessionState::Running
    );

    server.world.resource::<NetSession>().stop().unwrap();
    for _ in 0..4 {
        server.update();
        client.update();
    }
    let status = session_status(&client.world.resource::<NetSession>());
    assert_eq!(status.role, SessionRole::Offline);
    assert_eq!(status.state, SessionState::Stopped);
    assert!(client.world.resource::<NetSession>().connections().is_empty());

    server
        .world
        .resource::<NetSession>()
        .start_authority_at(SessionRole::Server, addr(6200), None)
        .unwrap();
    client
        .world
        .resource::<NetSession>()
        .start_client_at(addr(6200), None)
        .unwrap();
    for _ in 0..4 {
        server.update();
        client.update();
    }
    let restarted = session_status(&client.world.resource::<NetSession>());
    assert_eq!(restarted.role, SessionRole::Client);
    assert_eq!(restarted.state, SessionState::Running);
    assert_eq!(restarted.generation.value(), 2);
}

#[test]
fn app_shutdown_joins_background_network_driver() {
    let fabric = LoopbackFabric::new();
    let mut app = App::new();
    app.add_plugin(NetPlugin::new().transport(loopback_transport(fabric, addr(6300))));
    app.world
        .resource::<NetSession>()
        .start_authority_at(SessionRole::Server, addr(6300), None)
        .unwrap();

    app.shutdown().expect("network app shutdown");
    app.shutdown().expect("repeated network app shutdown");

    let status = session_status(&app.world.resource::<NetSession>());
    assert_eq!(status.role, SessionRole::Offline);
    assert_eq!(status.state, SessionState::Stopped);
}

#[test]
#[should_panic(expected = "only one NetSession per World")]
fn world_rejects_a_second_network_session() {
    let mut app = App::new();
    app.add_plugin(NetPlugin::new().same_thread());
    app.add_plugin(NetPlugin::new().same_thread());
}

#[test]
fn failed_client_start_can_retry_after_server_starts() {
    let fabric = LoopbackFabric::new();
    let mut client = App::new();
    client.add_plugin(
        NetPlugin::new()
            .transport(loopback_transport(fabric.clone(), addr(6401)))
            .same_thread(),
    );
    client
        .world
        .resource::<NetSession>()
        .start_client_at(addr(6400), None)
        .unwrap();
    client.update();
    assert_eq!(
        session_status(&client.world.resource::<NetSession>()).state,
        SessionState::Stopped
    );

    let mut server = App::new();
    server.add_plugin(
        NetPlugin::new()
            .transport(loopback_transport(fabric, addr(6400)))
            .same_thread(),
    );
    server
        .world
        .resource::<NetSession>()
        .start_authority_at(SessionRole::Server, addr(6400), None)
        .unwrap();
    server.update();

    client
        .world
        .resource::<NetSession>()
        .start_client_at(addr(6400), None)
        .unwrap();
    for _ in 0..4 {
        server.update();
        client.update();
    }
    let status = session_status(&client.world.resource::<NetSession>());
    assert_eq!(status.state, SessionState::Running);
    assert_eq!(status.generation.value(), 2);
}

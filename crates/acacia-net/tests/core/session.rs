use super::*;

#[test]
fn session_is_inert_and_restart_increments_generation() {
    let fabric = LoopbackFabric::new();
    let mut app = App::new();
    app.add_plugin(
        NetPlugin::new()
            .transport(TransportConfig::Loopback {
                fabric: fabric.clone(),
                local: addr(6101),
            })
            .same_thread(),
    );

    let initial = app.world.resource::<Net>().status();
    assert_eq!(initial.role, SessionRole::Offline);
    assert_eq!(initial.state, SessionState::Stopped);
    assert_eq!(initial.generation.0, 0);
    let mut probe = fabric.endpoint(addr(6102));
    assert!(acacia_net::core::transport::Transport::connect(&mut probe, addr(6100)).is_err());
    drop(probe);

    app.world
        .resource::<Net>()
        .start_server(addr(6100))
        .expect("schedule server start");
    assert_eq!(
        app.world.resource::<Net>().status().state,
        SessionState::Starting
    );
    app.run_once();
    let first = app.world.resource::<Net>().status();
    assert_eq!(first.role, SessionRole::Server);
    assert_eq!(first.state, SessionState::Listening);
    assert_eq!(first.generation.0, 1);

    assert!(app
        .world
        .resource::<Net>()
        .start_client(addr(6102))
        .is_err());

    app.world.resource::<Net>().stop().expect("schedule stop");
    assert_eq!(
        app.world.resource::<Net>().status().state,
        SessionState::Stopping
    );
    app.update();
    let stopped = app.world.resource::<Net>().status();
    assert_eq!(stopped.role, SessionRole::Offline);
    assert_eq!(stopped.state, SessionState::Stopped);
    assert_eq!(stopped.generation, first.generation);

    app.world
        .resource::<Net>()
        .start_host(addr(6100))
        .expect("schedule host restart");
    app.update();
    let second = app.world.resource::<Net>().status();
    assert_eq!(second.role, SessionRole::Host);
    assert_eq!(second.state, SessionState::Listening);
    assert_eq!(second.generation.0, 2);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn same_thread_stop_and_wait_accepts_an_already_stopped_session() {
    let fabric = LoopbackFabric::new();
    let mut app = App::new();
    app.add_plugin(
        NetPlugin::new()
            .transport(TransportConfig::Loopback {
                fabric,
                local: addr(6103),
            })
            .same_thread(),
    );

    let net = app.world.resource::<Net>();
    assert_eq!(net.status().state, SessionState::Stopped);
    net.stop_and_wait(Duration::ZERO)
        .expect("an already-stopped session is complete");
    assert_eq!(net.status().state, SessionState::Stopped);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn same_thread_stop_and_wait_allows_immediate_loopback_restart() {
    let fabric = LoopbackFabric::new();
    let mut app = App::new();
    app.add_plugin(
        NetPlugin::new()
            .transport(TransportConfig::Loopback {
                fabric,
                local: addr(6105),
            })
            .same_thread(),
    );

    app.world
        .resource::<Net>()
        .start_server(addr(6104))
        .expect("schedule server start");
    app.update();
    assert_eq!(
        app.world.resource::<Net>().status().state,
        SessionState::Listening
    );

    app.world
        .resource::<Net>()
        .stop_and_wait(Duration::ZERO)
        .expect("same-thread stop completes in one pump");
    assert_eq!(
        app.world.resource::<Net>().status().state,
        SessionState::Stopped
    );

    app.world
        .resource::<Net>()
        .start_host(addr(6104))
        .expect("immediate host restart");
    app.update();
    let restarted = app.world.resource::<Net>().status();
    assert_eq!(restarted.role, SessionRole::Host);
    assert_eq!(restarted.state, SessionState::Listening);
    assert_eq!(restarted.generation.0, 2);
}

#[test]
fn blocking_stop_allows_immediate_background_driver_restart() {
    let fabric = LoopbackFabric::new();
    let mut app = App::new();
    app.add_plugin(NetPlugin::new().transport(TransportConfig::Loopback {
        fabric,
        local: addr(6111),
    }));

    let net = app.world.resource::<Net>();
    net.start_server(addr(6110)).expect("server start");
    let deadline = std::time::Instant::now() + Duration::from_secs(1);
    while net.status().state != SessionState::Listening {
        assert!(std::time::Instant::now() < deadline, "server did not start");
        std::thread::sleep(Duration::from_millis(1));
    }

    net.stop_and_wait(Duration::from_secs(1))
        .expect("bounded stop");
    assert_eq!(net.status().state, SessionState::Stopped);
    net.start_host(addr(6110)).expect("immediate restart");
    let deadline = std::time::Instant::now() + Duration::from_secs(1);
    while net.status().state != SessionState::Listening {
        assert!(std::time::Instant::now() < deadline, "host did not restart");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(net.status().role, SessionRole::Host);
}

#[test]
fn client_upstream_disconnect_returns_session_to_stopped() {
    let fabric = LoopbackFabric::new();
    let mut server = App::new();
    server.add_plugin(
        NetPlugin::new()
            .transport(TransportConfig::Loopback {
                fabric: fabric.clone(),
                local: addr(6200),
            })
            .same_thread(),
    );
    server
        .world
        .resource::<Net>()
        .start_server(addr(6200))
        .unwrap();

    let mut client = App::new();
    client.add_plugin(
        NetPlugin::new()
            .transport(TransportConfig::Loopback {
                fabric,
                local: addr(6201),
            })
            .same_thread(),
    );
    client
        .world
        .resource::<Net>()
        .start_client(addr(6200))
        .unwrap();

    for _ in 0..4 {
        server.update();
        client.update();
    }
    assert_eq!(
        client.world.resource::<Net>().status().state,
        SessionState::Running
    );

    server.world.resource::<Net>().stop().unwrap();
    for _ in 0..4 {
        server.update();
        client.update();
    }
    let status = client.world.resource::<Net>().status();
    assert_eq!(status.role, SessionRole::Offline);
    assert_eq!(status.state, SessionState::Stopped);
    assert!(client.world.resource::<Net>().connections().is_empty());

    server
        .world
        .resource::<Net>()
        .start_server(addr(6200))
        .unwrap();
    client
        .world
        .resource::<Net>()
        .start_client(addr(6200))
        .unwrap();
    for _ in 0..4 {
        server.update();
        client.update();
    }
    let restarted = client.world.resource::<Net>().status();
    assert_eq!(restarted.role, SessionRole::Client);
    assert_eq!(restarted.state, SessionState::Running);
    assert_eq!(restarted.generation.0, 2);
}

#[test]
fn app_shutdown_joins_background_network_driver() {
    let fabric = LoopbackFabric::new();
    let mut app = App::new();
    app.add_plugin(NetPlugin::new().transport(TransportConfig::Loopback {
        fabric,
        local: addr(6300),
    }));
    app.world
        .resource::<Net>()
        .start_server(addr(6300))
        .unwrap();

    app.shutdown().expect("network app shutdown");
    app.shutdown().expect("repeated network app shutdown");

    let status = app.world.resource::<Net>().status();
    assert_eq!(status.role, SessionRole::Offline);
    assert_eq!(status.state, SessionState::Stopped);
}

#[test]
#[should_panic(expected = "only one NetworkSession per World")]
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
            .transport(TransportConfig::Loopback {
                fabric: fabric.clone(),
                local: addr(6401),
            })
            .same_thread(),
    );
    client
        .world
        .resource::<Net>()
        .start_client(addr(6400))
        .unwrap();
    client.update();
    assert_eq!(
        client.world.resource::<Net>().status().state,
        SessionState::Stopped
    );

    let mut server = App::new();
    server.add_plugin(
        NetPlugin::new()
            .transport(TransportConfig::Loopback {
                fabric,
                local: addr(6400),
            })
            .same_thread(),
    );
    server
        .world
        .resource::<Net>()
        .start_server(addr(6400))
        .unwrap();
    server.update();

    client
        .world
        .resource::<Net>()
        .start_client(addr(6400))
        .unwrap();
    for _ in 0..4 {
        server.update();
        client.update();
    }
    let status = client.world.resource::<Net>().status();
    assert_eq!(status.state, SessionState::Running);
    assert_eq!(status.generation.0, 2);
}

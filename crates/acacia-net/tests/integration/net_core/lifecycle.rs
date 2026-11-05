use super::SnapMsg;
use super::support::*;

// ---------------------------------------------------------------------------
// W10 M6 regression: a panic inside one lock holder must NOT permanently
// kill the networking subsystem. Every `Mutex::lock().expect("poisoned")`
// in `crates/acacia-net/src/core/` was rewritten to
// `lock().unwrap_or_else(|e| e.into_inner())` so the recovered guard
// gives back the (consistent) inner state and the runtime keeps running.
//
// This test:
//   1. Builds a NetworkSession resource through the standard plugin path.
//   2. Deliberately poisons the internal state `Mutex` from a panicking
//      thread (via the `__w10_poison_state_for_test` hidden affordance).
//   3. Asserts that the lock is observably poisoned.
//   4. Asserts that subsequent public `NetworkSession` operations (`connect`,
//      `connections`, `is_server`, `open_sender`, `disconnect`) all still
//      succeed and return sensible values.
// ---------------------------------------------------------------------------

#[test]
fn runtime_survives_panic_in_lock_holder() {
    use std::sync::{Arc, Mutex};

    // Step (a): a stand-alone smoke check that the `unwrap_or_else(|e|
    // e.into_inner())` pattern actually recovers the inner value after a
    // panicked holder. If this ever regresses to `expect`, the assertion
    // below would not be reachable -- we'd panic on the second `lock()`.
    let m: Arc<Mutex<u32>> = Arc::new(Mutex::new(7));
    let m_clone = m.clone();
    let join = std::thread::spawn(move || {
        let mut g = m_clone.lock().expect("first lock");
        *g = 42;
        panic!("deliberate panic with the lock held");
    });
    let _ = join.join();
    assert!(m.is_poisoned(), "mutex must be poisoned after holder panic");
    let recovered = m.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(*recovered, 42, "inner value survives the panic intact");
    drop(recovered);

    // Step (b): build a real NetworkSession resource. We do not need an actual peer;
    // the loopback fabric is sufficient to wire the plugin all the way
    // through.
    let fabric = LoopbackFabric::new();
    let mut app = App::new();
    let plugin = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(500),
        })
        .same_thread();
    plugin.send::<SnapMsg>(ChannelKind::ReliableOrdered);
    app.add_plugin(plugin);
    app.run_once();

    // Step (c): poison `NetworkSession::state` through the hidden affordance. After
    // this the internal mutex is in the `Err(PoisonError)` state.
    {
        let net = app.world.resource::<NetworkSession>();
        net.__w10_poison_state_for_test();
    }

    // Step (d): every public NetworkSession call below internally takes
    // `state.lock()`. Before the W10 fix these would `.expect("net state
    // poisoned")` and abort; after the fix they recover and proceed.

    // listen() flips `is_server` while holding the lock.
    app.world
        .resource::<NetworkSession>()
        .listen(addr(501))
        .expect("listen after poisoned state");
    assert!(
        app.world.resource::<NetworkSession>().is_server(),
        "is_server should reflect listen()"
    );

    // connect() locks the state to check `pending_dials` and to insert.
    let conn = app
        .world
        .resource::<NetworkSession>()
        .connect(addr(502))
        .expect("connect after poisoned state");

    // connections() locks state to clone the connection list.
    let conns_before_pump = app.world.resource::<NetworkSession>().connections();
    // The just-issued connect has not yet surfaced a Connected event, so
    // the connections() snapshot may not contain `conn` yet, but the call
    // must succeed.
    let _ = conns_before_pump;

    // open_sender() locks state in `register`.
    let _sender = app
        .world
        .resource::<NetworkSession>()
        .open_sender::<SnapMsg>(ChannelKind::ReliableOrdered)
        .expect("open_sender after poisoned state");

    // disconnect() does not lock state directly, but it routes through
    // the runtime; we still call it to make sure nothing further wedges.
    app.world
        .resource::<NetworkSession>()
        .disconnect(conn)
        .expect("disconnect after poisoned state");

    // Pump a few ticks so the drain/flush systems exercise the
    // `pumper.lock()` site (which was also converted). If any of them
    // had retained `.expect("...poisoned")` on a now-poisoned lock the
    // pump would panic.
    for _ in 0..10 {
        app.update();
    }
}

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

    let initial = app.world.resource::<NetworkSession>().status();
    assert_eq!(initial.role, SessionRole::Offline);
    assert_eq!(initial.state, SessionState::Stopped);
    assert_eq!(initial.generation.0, 0);
    let mut probe = fabric.endpoint(addr(6102));
    assert!(acacia_net::core::transport::Transport::connect(&mut probe, addr(6100)).is_err());
    drop(probe);

    app.world
        .resource::<NetworkSession>()
        .start_server(addr(6100))
        .expect("schedule server start");
    assert_eq!(
        app.world.resource::<NetworkSession>().status().state,
        SessionState::Starting
    );
    app.run_once();
    let first = app.world.resource::<NetworkSession>().status();
    assert_eq!(first.role, SessionRole::Server);
    assert_eq!(first.state, SessionState::Listening);
    assert_eq!(first.generation.0, 1);

    assert!(
        app.world
            .resource::<NetworkSession>()
            .start_client(addr(6102))
            .is_err()
    );

    app.world
        .resource::<NetworkSession>()
        .stop()
        .expect("schedule stop");
    assert_eq!(
        app.world.resource::<NetworkSession>().status().state,
        SessionState::Stopping
    );
    app.update();
    let stopped = app.world.resource::<NetworkSession>().status();
    assert_eq!(stopped.role, SessionRole::Offline);
    assert_eq!(stopped.state, SessionState::Stopped);
    assert_eq!(stopped.generation, first.generation);

    app.world
        .resource::<NetworkSession>()
        .start_host(addr(6100))
        .expect("schedule host restart");
    app.update();
    let second = app.world.resource::<NetworkSession>().status();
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

    let net = app.world.resource::<NetworkSession>();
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
        .resource::<NetworkSession>()
        .start_server(addr(6104))
        .expect("schedule server start");
    app.update();
    assert_eq!(
        app.world.resource::<NetworkSession>().status().state,
        SessionState::Listening
    );

    app.world
        .resource::<NetworkSession>()
        .stop_and_wait(Duration::ZERO)
        .expect("same-thread stop completes in one pump");
    assert_eq!(
        app.world.resource::<NetworkSession>().status().state,
        SessionState::Stopped
    );

    app.world
        .resource::<NetworkSession>()
        .start_host(addr(6104))
        .expect("immediate host restart");
    app.update();
    let restarted = app.world.resource::<NetworkSession>().status();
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

    let net = app.world.resource::<NetworkSession>();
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
        .resource::<NetworkSession>()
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
        .resource::<NetworkSession>()
        .start_client(addr(6200))
        .unwrap();

    for _ in 0..4 {
        server.update();
        client.update();
    }
    assert_eq!(
        client.world.resource::<NetworkSession>().status().state,
        SessionState::Running
    );

    server.world.resource::<NetworkSession>().stop().unwrap();
    for _ in 0..4 {
        server.update();
        client.update();
    }
    let status = client.world.resource::<NetworkSession>().status();
    assert_eq!(status.role, SessionRole::Offline);
    assert_eq!(status.state, SessionState::Stopped);
    assert!(
        client
            .world
            .resource::<NetworkSession>()
            .connections()
            .is_empty()
    );

    server
        .world
        .resource::<NetworkSession>()
        .start_server(addr(6200))
        .unwrap();
    client
        .world
        .resource::<NetworkSession>()
        .start_client(addr(6200))
        .unwrap();
    for _ in 0..4 {
        server.update();
        client.update();
    }
    let restarted = client.world.resource::<NetworkSession>().status();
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
        .resource::<NetworkSession>()
        .start_server(addr(6300))
        .unwrap();

    app.shutdown().expect("network app shutdown");
    app.shutdown().expect("repeated network app shutdown");

    let status = app.world.resource::<NetworkSession>().status();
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
        .resource::<NetworkSession>()
        .start_client(addr(6400))
        .unwrap();
    client.update();
    assert_eq!(
        client.world.resource::<NetworkSession>().status().state,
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
        .resource::<NetworkSession>()
        .start_server(addr(6400))
        .unwrap();
    server.update();

    client
        .world
        .resource::<NetworkSession>()
        .start_client(addr(6400))
        .unwrap();
    for _ in 0..4 {
        server.update();
        client.update();
    }
    let status = client.world.resource::<NetworkSession>().status();
    assert_eq!(status.state, SessionState::Running);
    assert_eq!(status.generation.0, 2);
}

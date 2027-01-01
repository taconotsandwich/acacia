use super::*;
use acacia_net::SessionRole;
use acacia_net::engine::NetSessionEngine as _;
use acacia_net::engine::{connection_id, connection_id_raw};

// ---------------------------------------------------------------------------
// local_client_id returns 0 on the authority and its server-issued id on a client.
// ---------------------------------------------------------------------------

#[test]
fn local_client_id_server_returns_zero_sentinel() {
    let fabric = LoopbackFabric::new();
    let mut server = boot_app(2701, &fabric);

    // Call listen so `NetSession::is_server()` flips to true.
    server
        .world
        .resource::<NetSession>()
        .start_authority_at(SessionRole::Server, addr(2701), None)
        .expect("listen");

    enter_world(&mut server.world, |_| {
        let mut id: u64 = 9999;
        let st = call_local_client_id(&mut id);
        assert_eq!(st, StatusCode::Ok as u32);
        assert_eq!(
            id, 0,
            "server-side local_client_id must return the 0 sentinel; got {id}"
        );
    })
    .expect("no world is bound");
}

#[test]
fn local_client_id_client_returns_authoritative_server_id() {
    let fabric = LoopbackFabric::new();
    let mut server = boot_app(2711, &fabric);
    let mut client = boot_app(2712, &fabric);

    // Server side listen so the upstream link can be observed.
    server
        .world
        .resource::<NetSession>()
        .start_authority_at(SessionRole::Server, addr(2711), None)
        .expect("listen");

    // Pre-conn: client has no outbound; FFI should return 0.
    enter_world(&mut client.world, |_| {
        let mut id_pre: u64 = 0;
        let st = call_local_client_id(&mut id_pre);
        assert_eq!(st, StatusCode::Ok as u32);
        assert_eq!(id_pre, 0, "client with no outbound link should report 0");
    })
    .expect("no world is bound");

    // Dial.
    let _conn = client
        .world
        .resource::<NetSession>()
        .connect(addr(2711))
        .expect("connect");

    // Pump until the authority assignment is available on the client side.
    for _ in 0..200 {
        server.update();
        client.update();
        if client
            .world
            .resource::<NetSession>()
            .authoritative_client_id()
            .is_some()
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }

    enter_world(&mut client.world, |_| {
        let mut id_post: u64 = 0;
        let st = call_local_client_id(&mut id_post);
        assert_eq!(st, StatusCode::Ok as u32);
        assert!(
            id_post != 0,
            "client with an authority assignment should report a non-zero id; got {id_post}"
        );
        assert!(
            server
                .world
                .resource::<NetSession>()
                .connections()
                .contains(&connection_id(id_post)),
            "client id must be in the server's connection-id namespace"
        );
    })
    .expect("no world is bound");
}

#[test]
fn local_client_id_distinguishes_two_clients_with_same_local_link_id() {
    let fabric = LoopbackFabric::new();
    let mut server = boot_app(2721, &fabric);
    let mut first = boot_app(2722, &fabric);
    let mut second = boot_app(2723, &fabric);
    server
        .world
        .resource::<NetSession>()
        .start_authority_at(SessionRole::Server, addr(2721), None)
        .expect("listen");

    let first_local_link = first
        .world
        .resource::<NetSession>()
        .connect(addr(2721))
        .expect("connect first client");
    for _ in 0..200 {
        server.update();
        first.update();
        if first.world.resource::<NetSession>().authoritative_client_id().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }

    let second_local_link = second
        .world
        .resource::<NetSession>()
        .connect(addr(2721))
        .expect("connect second client");
    for _ in 0..200 {
        server.update();
        first.update();
        second.update();
        if second
            .world
            .resource::<NetSession>()
            .authoritative_client_id()
            .is_some()
            && server.world.resource::<NetSession>().connections().len() == 2
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }

    let first_id = enter_world(&mut first.world, |_| {
        let mut first_id = 0;
        assert_eq!(call_local_client_id(&mut first_id), StatusCode::Ok as u32);
        first_id
    })
    .expect("no world is bound");

    let second_id = enter_world(&mut second.world, |_| {
        let mut second_id = 0;
        assert_eq!(call_local_client_id(&mut second_id), StatusCode::Ok as u32);
        second_id
    })
    .expect("no world is bound");

    let server_connections = server.world.resource::<NetSession>().connections();
    assert_eq!(first_local_link, second_local_link);
    assert_ne!(first_id, 0);
    assert_ne!(second_id, 0);
    assert_ne!(first_id, second_id);
    assert!(server_connections.contains(&connection_id(first_id)));
    assert!(server_connections.contains(&connection_id(second_id)));
    assert_ne!(second_id, connection_id_raw(second_local_link));
}

// ---------------------------------------------------------------------------
// acacia_net_bound_endpoints copies out what the server or host listens on.
// ---------------------------------------------------------------------------

/// Start a server with `listeners` in the world of `app`.
#[cfg(feature = "websocket")]
fn start_server(app: &App, listeners: Vec<acacia_net::NetworkListener>) {
    let key = acacia_net::JoinTicketSigningKey::from_bytes(1, &[7; 32]).expect("a signing key");
    let validation = acacia_net::JoinTicketValidationOptions::new("bound-endpoints");
    let authenticator = acacia_net::JoinTicketAuthenticator::new(key, validation).expect("an authenticator");
    let options = acacia_net::NetworkServerOptions::new(listeners, authenticator).expect("server options");
    app.world
        .resource::<NetSession>()
        .start_server(options)
        .expect("the server starts");
}

#[cfg(feature = "websocket")]
fn websocket_listener(path: &str) -> acacia_net::NetworkListener {
    let security = acacia_net::WebSocketServerSecurity::local_development();
    acacia_net::NetworkListener::websocket("127.0.0.1", 0, path, security).expect("a listener")
}

/// The port of each endpoint the session in the world of `app` listens on.
#[cfg(feature = "websocket")]
fn bound_ports(app: &App) -> Vec<u16> {
    let bound = app.world.resource::<NetSession>().bound_endpoints();
    bound.iter().map(acacia_net::NetworkEndpoint::port).collect()
}

#[test]
fn bound_endpoints_are_empty_without_a_server() {
    let mut app = App::new();
    app.add_plugin(NetPlugin::new().same_thread());
    enter_world(&mut app.world, |_| {
        assert_eq!(call_bound_endpoints(&mut []), 0, "{}", read_error());
    })
    .expect("no world is bound");
}

#[cfg(feature = "websocket")]
#[test]
fn bound_endpoints_are_written_only_when_the_buffer_holds_them_all() {
    let mut app = App::new();
    app.add_plugin(NetPlugin::new().same_thread());
    start_server(&app, vec![websocket_listener("/game")]);
    let expected = format!("ws://127.0.0.1:{}/game", bound_ports(&app)[0]);

    enter_world(&mut app.world, |_| {
        let length = expected.len() as i32;
        assert_eq!(call_bound_endpoints(&mut []), length, "{}", read_error());

        let mut short = vec![0xAA; expected.len() - 1];
        assert_eq!(call_bound_endpoints(&mut short), length);
        assert!(
            short.iter().all(|byte| *byte == 0xAA),
            "a short buffer is left as it was"
        );

        let mut text = vec![0; expected.len()];
        assert_eq!(call_bound_endpoints(&mut text), length);
        assert_eq!(std::str::from_utf8(&text), Ok(expected.as_str()));

        assert_eq!(ffi::acacia_net_stop(), StatusCode::Ok as u32, "{}", read_error());
        assert_eq!(call_bound_endpoints(&mut []), 0, "a stopped server listens on nothing");
    })
    .expect("no world is bound");
}

#[cfg(all(feature = "quic", feature = "websocket"))]
#[test]
fn bound_endpoints_are_separated_by_newlines_in_listener_order() {
    let mut app = App::new();
    app.add_plugin(NetPlugin::new().same_thread());
    let identity = QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let quic = acacia_net::NetworkListener::quic("127.0.0.1", 0, identity.server_identity()).expect("a listener");
    let listeners = vec![websocket_listener("/a,b"), quic, websocket_listener("/")];
    start_server(&app, listeners);
    let ports = bound_ports(&app);
    let expected = format!(
        "ws://127.0.0.1:{}/a,b\nquic://127.0.0.1:{}\nws://127.0.0.1:{}/",
        ports[0], ports[1], ports[2]
    );

    enter_world(&mut app.world, |_| {
        let mut text = vec![0; expected.len()];
        assert_eq!(
            call_bound_endpoints(&mut text),
            expected.len() as i32,
            "{}",
            read_error()
        );
        assert_eq!(std::str::from_utf8(&text), Ok(expected.as_str()));
    })
    .expect("no world is bound");
}

#[test]
fn bound_endpoints_report_a_failed_call_apart_from_an_empty_answer() {
    acacia_error_clear();
    assert_eq!(call_bound_endpoints(&mut []), i32::MIN);
    assert!(read_error().contains("world pointer not set"), "{}", read_error());

    enter_world(&mut acacia_ecs::World::new(), |_| {
        assert_eq!(call_bound_endpoints(&mut []), i32::MIN);
        assert!(
            read_error().contains("NetSession resource not installed"),
            "{}",
            read_error()
        );
    })
    .expect("no world is bound");

    let mut app = App::new();
    app.add_plugin(NetPlugin::new().same_thread());
    enter_world(&mut app.world, |_| {
        let mut text = [0u8; 1];
        // SAFETY: a negative length is refused before the buffer is touched.
        let refused = unsafe { ffi::acacia_net_bound_endpoints(text.as_mut_ptr(), -1) };
        assert_eq!(refused, i32::MIN);
        assert!(read_error().contains("out_buf"), "{}", read_error());
    })
    .expect("no world is bound");
    acacia_error_clear();
}

// ---------------------------------------------------------------------------
// 10 concurrent `connect(addr)` calls return the same ConnectionId.
// ---------------------------------------------------------------------------

#[test]
fn connect_same_addr_returns_same_conn_id() {
    let fabric = LoopbackFabric::new();
    let _peer = fabric.endpoint(addr(2801));
    let mut client = boot_app(2802, &fabric);

    // First connect issues a dial.
    let first = client
        .world
        .resource::<NetSession>()
        .connect(addr(2801))
        .expect("first connect");

    // 9 more sequential connects to the same address while the first is
    // in flight must all dedup to the same id.
    for i in 1..10 {
        let id = client
            .world
            .resource::<NetSession>()
            .connect(addr(2801))
            .expect("repeat connect");
        assert_eq!(
            id, first,
            "connect attempt #{i} must dedup to the initial id; got {id:?} vs first {first:?}"
        );
    }

    // After the dial completes (Connected event), the pending_dial entry
    // is cleared and a fresh connect to the same address dials again.
    for _ in 0..200 {
        client.update();
        if !client.world.resource::<NetSession>().connections().is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    // The connection is now live. A repeat connect is allowed to either
    // (a) dedup-by-conn (existing entry is gone, so a fresh dial is fine)
    // or (b) dedup-by-pending if a new pending entry was just installed.
    // Either way the contract is "in-flight dial is deduped"; once the dial
    // completes, the policy becomes the caller's problem.
    let _ = client.world.resource::<NetSession>().connect(addr(2801));
}

#[test]
fn invalid_channel_kind_returns_invalid_argument() {
    let fabric = LoopbackFabric::new();
    let mut app = boot_app(2601, &fabric);
    enter_world(&mut app.world, |_| {
        let st = ffi::acacia_net_register_send(0xABCD, 99);
        assert_eq!(st, StatusCode::InvalidArgument as u32);
    })
    .expect("no world is bound");
}

// ---------------------------------------------------------------------------
// Standalone handles are registry IDs, never addresses. Arbitrary integers
// must be rejected without any memory dereference.
// ---------------------------------------------------------------------------

#[test]
fn standalone_tick_rejects_invalid_handle() {
    for mut handle in [1_234_567_890_u64, u64::MAX, 0xACAC_1A00_DEAD_BEEF] {
        let invalid_handle = handle;
        let tick = call_standalone_tick(handle);
        assert_eq!(tick, StatusCode::InvalidArgument as u32);
        let destroy = call_standalone_destroy(&mut handle);
        assert_eq!(destroy, StatusCode::InvalidArgument as u32);
        assert_eq!(handle, invalid_handle);
    }
}

// ---------------------------------------------------------------------------
// acacia_net_message_type_id_from_path must cap `path_len` at
// 4096 bytes; an oversized value must return InvalidArgument without
// touching the pointed-at buffer.
// ---------------------------------------------------------------------------

#[test]
fn type_id_from_path_caps_oversize_path() {
    let path = b"my_game::Combat::RequestFire";
    let mut out: u64 = 0;
    let st = call_message_type_id_from_path_over_cap(path, &mut out);
    assert_eq!(st, StatusCode::InvalidArgument as u32);
    assert_eq!(out, 0, "out_id must not be written on rejection");
}

#[test]
#[cfg(feature = "quic")]
fn authenticated_socket_address_length_is_capped_before_slice_creation() {
    let one_byte = b"x";
    let mut validator_lease = 0;
    let status = call_quic_listen_with_overlong_address(one_byte, &mut validator_lease);
    assert_eq!(status, StatusCode::InvalidArgument as u32);
    assert!(read_error().contains("256-byte cap"));
    assert_eq!(validator_lease, 0);
    acacia_error_clear();
}

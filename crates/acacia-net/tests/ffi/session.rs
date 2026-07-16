use super::*;

// ---------------------------------------------------------------------------
// local_client_id returns 0 on the authority and its server-issued id on a client.
// ---------------------------------------------------------------------------

#[test]
fn local_client_id_server_returns_zero_sentinel() {
    let fabric = LoopbackFabric::new();
    let mut server = boot_app(2701, &fabric);

    // Call listen so `NetworkSession::is_server()` flips to true.
    server
        .world
        .resource::<NetworkSession>()
        .listen(addr(2701))
        .expect("listen");

    set_world_ptr(&mut server.world as *mut acacia_ecs::World);
    let mut id: u64 = 9999;
    let st = unsafe { ffi::acacia_net_local_client_id(&mut id) };
    assert_eq!(st, StatusCode::Ok as u32);
    assert_eq!(
        id, 0,
        "server-side local_client_id must return the 0 sentinel; got {id}"
    );
    clear_world_ptr();
}

#[test]
fn local_client_id_client_returns_authoritative_server_id() {
    let fabric = LoopbackFabric::new();
    let mut server = boot_app(2711, &fabric);
    let mut client = boot_app(2712, &fabric);

    // Server side listen so the upstream link can be observed.
    server
        .world
        .resource::<NetworkSession>()
        .listen(addr(2711))
        .expect("listen");

    // Pre-conn: client has no outbound; FFI should return 0.
    set_world_ptr(&mut client.world as *mut acacia_ecs::World);
    let mut id_pre: u64 = 0;
    let st = unsafe { ffi::acacia_net_local_client_id(&mut id_pre) };
    assert_eq!(st, StatusCode::Ok as u32);
    assert_eq!(id_pre, 0, "client with no outbound link should report 0");
    clear_world_ptr();

    // Dial.
    let _conn = client
        .world
        .resource::<NetworkSession>()
        .connect(addr(2711))
        .expect("connect");

    // Pump until the authority assignment is available on the client side.
    for _ in 0..200 {
        server.update();
        client.update();
        if client
            .world
            .resource::<NetworkSession>()
            .authoritative_client_id()
            .is_some()
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }

    set_world_ptr(&mut client.world as *mut acacia_ecs::World);
    let mut id_post: u64 = 0;
    let st = unsafe { ffi::acacia_net_local_client_id(&mut id_post) };
    assert_eq!(st, StatusCode::Ok as u32);
    assert!(
        id_post != 0,
        "client with an authority assignment should report a non-zero id; got {id_post}"
    );
    assert!(
        server
            .world
            .resource::<NetworkSession>()
            .connections()
            .contains(&acacia_net::ConnectionId(id_post)),
        "client id must be in the server's connection-id namespace"
    );
    clear_world_ptr();
}

#[test]
fn local_client_id_distinguishes_two_clients_with_same_local_link_id() {
    let fabric = LoopbackFabric::new();
    let mut server = boot_app(2721, &fabric);
    let mut first = boot_app(2722, &fabric);
    let mut second = boot_app(2723, &fabric);
    server
        .world
        .resource::<NetworkSession>()
        .listen(addr(2721))
        .expect("listen");

    let first_local_link = first
        .world
        .resource::<NetworkSession>()
        .connect(addr(2721))
        .expect("connect first client");
    for _ in 0..200 {
        server.update();
        first.update();
        if first
            .world
            .resource::<NetworkSession>()
            .authoritative_client_id()
            .is_some()
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }

    let second_local_link = second
        .world
        .resource::<NetworkSession>()
        .connect(addr(2721))
        .expect("connect second client");
    for _ in 0..200 {
        server.update();
        first.update();
        second.update();
        if second
            .world
            .resource::<NetworkSession>()
            .authoritative_client_id()
            .is_some()
            && server
                .world
                .resource::<NetworkSession>()
                .connections()
                .len()
                == 2
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }

    set_world_ptr(&mut first.world as *mut acacia_ecs::World);
    let mut first_id = 0;
    assert_eq!(
        unsafe { ffi::acacia_net_local_client_id(&mut first_id) },
        StatusCode::Ok as u32
    );
    clear_world_ptr();

    set_world_ptr(&mut second.world as *mut acacia_ecs::World);
    let mut second_id = 0;
    assert_eq!(
        unsafe { ffi::acacia_net_local_client_id(&mut second_id) },
        StatusCode::Ok as u32
    );
    clear_world_ptr();

    let server_connections = server.world.resource::<NetworkSession>().connections();
    assert_eq!(first_local_link, second_local_link);
    assert_ne!(first_id, 0);
    assert_ne!(second_id, 0);
    assert_ne!(first_id, second_id);
    assert!(server_connections.contains(&acacia_net::ConnectionId(first_id)));
    assert!(server_connections.contains(&acacia_net::ConnectionId(second_id)));
    assert_ne!(second_id, second_local_link.0);
}

// ---------------------------------------------------------------------------
// W9 C-B3: 10 concurrent `connect(addr)` calls return the same ConnectionId.
// ---------------------------------------------------------------------------

#[test]
fn connect_same_addr_returns_same_conn_id() {
    let fabric = LoopbackFabric::new();
    let _peer = fabric.endpoint(addr(2801));
    let mut client = boot_app(2802, &fabric);

    // First connect issues a dial.
    let first = client
        .world
        .resource::<NetworkSession>()
        .connect(addr(2801))
        .expect("first connect");

    // 9 more sequential connects to the same address while the first is
    // in flight must all dedup to the same id.
    for i in 1..10 {
        let id = client
            .world
            .resource::<NetworkSession>()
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
        if !client
            .world
            .resource::<NetworkSession>()
            .connections()
            .is_empty()
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    // The connection is now live. A repeat connect is allowed to either
    // (a) dedup-by-conn (existing entry is gone, so a fresh dial is fine)
    // or (b) dedup-by-pending if a new pending entry was just installed.
    // Either way the spec is "in-flight dial is deduped"; once the dial
    // completes, the policy becomes the caller's problem.
    let _ = client
        .world
        .resource::<NetworkSession>()
        .connect(addr(2801));
}

#[test]
fn invalid_channel_kind_returns_invalid_argument() {
    let fabric = LoopbackFabric::new();
    let mut app = boot_app(2601, &fabric);
    set_world_ptr(&mut app.world as *mut acacia_ecs::World);
    let st = ffi::acacia_net_register_send(0xABCD, 99);
    assert_eq!(st, StatusCode::InvalidArgument as u32);
    clear_world_ptr();
}

// ---------------------------------------------------------------------------
// Standalone handles are registry IDs, never addresses. Arbitrary integers
// must be rejected without any memory dereference.
// ---------------------------------------------------------------------------

#[test]
fn standalone_tick_rejects_invalid_handle() {
    for mut handle in [1_234_567_890_u64, u64::MAX, 0xACAC_1A00_DEAD_BEEF] {
        let invalid_handle = handle;
        let tick = unsafe { ffi::acacia_net_standalone_tick(handle) };
        assert_eq!(tick, StatusCode::InvalidArgument as u32);
        let destroy = unsafe { ffi::acacia_net_standalone_destroy(&mut handle) };
        assert_eq!(destroy, StatusCode::InvalidArgument as u32);
        assert_eq!(handle, invalid_handle);
    }
}

// ---------------------------------------------------------------------------
// W10 M7: acacia_net_message_type_id_from_path must cap `path_len` at
// 4096 bytes; an oversized value must return InvalidArgument without
// touching the pointed-at buffer.
// ---------------------------------------------------------------------------

#[test]
fn type_id_from_path_caps_oversize_path() {
    let path = b"my_game::Combat::RequestFire";
    let mut out: u64 = 0;
    let st = unsafe {
        ffi::acacia_net_message_type_id_from_path(path.as_ptr(), 1_000_000, &mut out as *mut u64)
    };
    assert_eq!(st, StatusCode::InvalidArgument as u32);
    assert_eq!(out, 0, "out_id must not be written on rejection");
}

#[test]
#[cfg(feature = "quic")]
fn authenticated_socket_address_length_is_capped_before_slice_creation() {
    let one_byte = b"x";
    let mut validator_lease = 0;
    let status = unsafe {
        ffi::acacia_net_quic_listen_authenticated_v1(
            one_byte.as_ptr(),
            1_000_000,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
            None,
            0,
            &mut validator_lease,
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument as u32);
    assert!(read_error().contains("256-byte cap"));
    assert_eq!(validator_lease, 0);
    acacia_clear_error();
}

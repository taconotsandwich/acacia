use super::*;

// ---------------------------------------------------------------------------
// 6. NetEvent::Connected polled through `acacia_net_drain_events`.
// ---------------------------------------------------------------------------

#[test]
fn drain_events_observes_connected() {
    let fabric = LoopbackFabric::new();
    let mut server = boot_app(2301, &fabric);
    let mut client = boot_app(2302, &fabric);
    server
        .world
        .resource::<NetworkSession>()
        .start_server(addr(2301))
        .unwrap();

    let _conn = client
        .world
        .resource::<NetworkSession>()
        .connect(addr(2301))
        .expect("connect");

    // Pump until the server side reports the Connected. We poll on the
    // *server* world because the loopback's accepted-side event is what
    // matters for the C# host-side path.
    let mut seen = false;
    for _ in 0..200 {
        server.update();
        client.update();

        set_world_ptr(&mut server.world as *mut acacia_ecs::World);
        let mut events = [FfiNetEvent::default(); 4];
        let mut count: i32 = 0;
        let st = unsafe {
            ffi::acacia_net_drain_events(events.as_mut_ptr(), events.len() as i32, &mut count)
        };
        assert_eq!(st, StatusCode::Ok as u32);
        for ev in &events[..count as usize] {
            if ev.kind == FfiNetEventKind::Connected as u8 {
                seen = true;
                assert_eq!(ev.has_conn, 1);
                assert!(ev.conn != 0, "Connected event has zero conn id");
                break;
            }
        }
        clear_world_ptr();
        if seen {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(seen, "server never observed NetEvent::Connected via FFI");
}

#[test]
fn event_burst_drains_destructively_without_duplicates_or_lost_detail() {
    use std::collections::HashSet;

    let fabric = LoopbackFabric::new();
    let mut server = boot_app(2311, &fabric);
    server
        .world
        .resource::<NetworkSession>()
        .start_server(addr(2311))
        .unwrap();

    const BURST: usize = 24;
    for index in 0..BURST {
        let conn = server
            .world
            .resource::<NetworkSession>()
            .connect(addr(32_000 + index as u16))
            .unwrap();
        assert_ne!(conn.0, 0);
    }
    server.update();
    set_world_ptr(&mut server.world as *mut acacia_ecs::World);

    let mut connections = HashSet::new();
    let mut details = HashSet::new();
    let mut total = 0;
    loop {
        let mut records = [FfiNetEvent::default(); 7];
        let mut count = 0;
        let status = unsafe {
            ffi::acacia_net_drain_events(records.as_mut_ptr(), records.len() as i32, &mut count)
        };
        assert_eq!(status, StatusCode::Ok as u32);
        if count == 0 {
            break;
        }
        for event in &records[..count as usize] {
            assert_eq!(event.kind, FfiNetEventKind::Error as u8);
            assert_eq!(event.has_conn, 1);
            assert_eq!(event.detail_truncated, 0);
            let detail = event_detail(event).to_owned();
            assert!(detail.contains("no loopback endpoint"), "{detail}");
            assert!(connections.insert(event.conn), "duplicate conn event");
            assert!(details.insert(detail), "detail belonged to another record");
            total += 1;
        }
    }
    assert_eq!(total, BURST);
    assert_eq!(connections.len(), BURST);
    assert_eq!(details.len(), BURST);

    let mut count = -1;
    let status = unsafe { ffi::acacia_net_drain_events(std::ptr::null_mut(), 0, &mut count) };
    assert_eq!(status, StatusCode::Ok as u32);
    assert_eq!(count, 0, "fully drained events must never repeat");
    clear_world_ptr();
}

#[test]
fn ffi_event_queue_overflow_is_counted_and_resets_on_restart() {
    let fabric = LoopbackFabric::new();
    let mut server = boot_app(2321, &fabric);
    server
        .world
        .resource::<NetworkSession>()
        .start_server(addr(2321))
        .unwrap();

    const EXTRA: usize = 3;
    for index in 0..(FFI_NET_EVENT_QUEUE_CAPACITY + EXTRA) {
        let conn = server
            .world
            .resource::<NetworkSession>()
            .connect(addr(40_000 + index as u16))
            .unwrap();
        assert_ne!(conn.0, 0);
    }
    server.update();
    set_world_ptr(&mut server.world as *mut acacia_ecs::World);

    let mut snapshot = FfiSessionStatus::default();
    assert_eq!(
        unsafe { ffi::acacia_net_session_status(&mut snapshot) },
        StatusCode::Ok as u32
    );
    assert_eq!(snapshot.engine_events_dropped, 0);
    assert_eq!(snapshot.ffi_events_dropped, EXTRA as u64);

    let mut records = vec![FfiNetEvent::default(); FFI_NET_EVENT_QUEUE_CAPACITY];
    let mut count = 0;
    assert_eq!(
        unsafe {
            ffi::acacia_net_drain_events(records.as_mut_ptr(), records.len() as i32, &mut count)
        },
        StatusCode::Ok as u32
    );
    assert_eq!(count as usize, FFI_NET_EVENT_QUEUE_CAPACITY);

    assert_eq!(ffi::acacia_net_stop(), StatusCode::Ok as u32);
    clear_world_ptr();
    server
        .world
        .resource::<NetworkSession>()
        .start_server(addr(2321))
        .unwrap();
    server.update();
    set_world_ptr(&mut server.world as *mut acacia_ecs::World);
    assert_eq!(
        unsafe { ffi::acacia_net_session_status(&mut snapshot) },
        StatusCode::Ok as u32
    );
    assert_eq!(snapshot.engine_events_dropped, 0);
    assert_eq!(snapshot.ffi_events_dropped, 0);

    count = -1;
    assert_eq!(
        unsafe { ffi::acacia_net_drain_events(std::ptr::null_mut(), 0, &mut count) },
        StatusCode::Ok as u32
    );
    assert_eq!(count, 0, "restart must clear prior-generation events");
    clear_world_ptr();
}

// ---------------------------------------------------------------------------
// 7. Conflict mapping: registering the same type id with two channel kinds
//    returns net_status::Conflict.
// ---------------------------------------------------------------------------

#[test]
fn double_register_with_different_channel_returns_conflict() {
    let fabric = LoopbackFabric::new();
    let mut app = boot_app(2401, &fabric);
    let type_id = ProbeMsg::type_id().raw();

    set_world_ptr(&mut app.world as *mut acacia_ecs::World);

    let st1 = ffi::acacia_net_register_send(type_id, ChannelKind::ReliableOrdered as u8);
    assert_eq!(st1, StatusCode::Ok as u32);

    let st2 = ffi::acacia_net_register_send(type_id, ChannelKind::Unreliable as u8);
    assert_eq!(st2, net_status::Conflict);

    clear_world_ptr();
}

// W9 C-B1: `acacia_net_rpc_send` (Single) round-trips a payload through
// the existing raw-bytes channel.
#[test]
fn rpc_send_single_round_trip() {
    let fabric = LoopbackFabric::new();
    let mut server = boot_app(2511, &fabric);
    let mut client = boot_app(2512, &fabric);
    server
        .world
        .resource::<NetworkSession>()
        .start_server(addr(2511))
        .unwrap();

    let type_id = ProbeMsg::type_id().raw();
    let channel = ChannelKind::ReliableOrdered as u8;

    set_world_ptr(&mut server.world as *mut acacia_ecs::World);
    assert_eq!(
        ffi::acacia_net_register_recv(type_id, channel),
        StatusCode::Ok as u32
    );
    clear_world_ptr();

    set_world_ptr(&mut client.world as *mut acacia_ecs::World);
    assert_eq!(
        ffi::acacia_net_register_send(type_id, channel),
        StatusCode::Ok as u32
    );
    clear_world_ptr();

    let _conn = client
        .world
        .resource::<NetworkSession>()
        .connect(addr(2511))
        .expect("connect");

    for _ in 0..50 {
        server.update();
        client.update();
    }
    let conn = client
        .world
        .resource::<NetworkSession>()
        .connections()
        .first()
        .copied()
        .expect("client connected");

    let msg = ProbeMsg {
        seq: 1234,
        text: "rpc-via-ffi".into(),
    };
    let payload = acacia_net::core::codec::encode_bounded_str(&msg).unwrap();

    set_world_ptr(&mut client.world as *mut acacia_ecs::World);
    // target_kind = 0 (Single)
    let st = unsafe {
        ffi::acacia_net_rpc_send(type_id, 0, conn.0, payload.as_ptr(), payload.len() as i32)
    };
    assert_eq!(
        st,
        StatusCode::Ok as u32,
        "rpc_send returned non-Ok status {st}; err='{}'",
        read_error()
    );
    clear_world_ptr();

    // Drain on the server side and assert the payload arrived.
    let mut got_payload: Option<Vec<u8>> = None;
    for _ in 0..200 {
        server.update();
        client.update();

        set_world_ptr(&mut server.world as *mut acacia_ecs::World);
        let mut len_out: i32 = 0;
        let st = unsafe { ffi::acacia_net_inbox_len(type_id, &mut len_out) };
        assert_eq!(st, StatusCode::Ok as u32);
        if len_out > 0 {
            let mut records = [FfiRawIncoming {
                from: 0,
                channel: 0,
                _pad: [0; 3],
                payload_offset: 0,
                payload_len: 0,
                _reserved: 0,
            }; 4];
            let mut payload_buf = [0u8; 1024];
            let mut count: i32 = 0;
            let mut payload_used: i32 = 0;
            let st = unsafe {
                ffi::acacia_net_inbox_drain(
                    type_id,
                    records.as_mut_ptr(),
                    records.len() as i32,
                    payload_buf.as_mut_ptr(),
                    payload_buf.len() as i32,
                    &mut count,
                    &mut payload_used,
                )
            };
            assert_eq!(st, StatusCode::Ok as u32);
            assert_eq!(count, 1);
            let rec = records[0];
            let off = rec.payload_offset as usize;
            let n = rec.payload_len as usize;
            got_payload = Some(payload_buf[off..off + n].to_vec());
            clear_world_ptr();
            break;
        }
        clear_world_ptr();
        std::thread::sleep(Duration::from_millis(1));
    }
    let got = got_payload.expect("server never received the RPC payload");
    assert_eq!(got, payload);
}

// `acacia_net_rpc_send` rejects Owner/Others because those targets must be
// pre-resolved to Single or All before crossing the FFI boundary.
#[test]
fn rpc_send_owner_and_others_are_invalid_ffi_targets() {
    let fabric = LoopbackFabric::new();
    let _app = boot_app(2521, &fabric);
    let st = unsafe {
        ffi::acacia_net_rpc_send(0, 2 /* Owner */, 0, std::ptr::null(), 0)
    };
    assert_eq!(st, StatusCode::InvalidArgument as u32);
    let st = unsafe {
        ffi::acacia_net_rpc_send(0, 3 /* Others */, 0, std::ptr::null(), 0)
    };
    assert_eq!(st, StatusCode::InvalidArgument as u32);
    let st = unsafe {
        ffi::acacia_net_rpc_send(0, 99 /* invalid */, 0, std::ptr::null(), 0)
    };
    assert_eq!(st, StatusCode::InvalidArgument as u32);
}

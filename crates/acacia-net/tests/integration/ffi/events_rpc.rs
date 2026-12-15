use super::*;

#[test]
fn drain_events_observes_connected_through_engine_queue() {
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

    let mut seen = false;
    for _ in 0..200 {
        server.update();
        client.update();

        enter_world(&mut server.world, |_| {
            let mut events = [FfiEngineEvent::default(); 8];
            let mut arena = [0u8; 2048];
            let (count, arena_used) = drain_engine_net_events(&mut events, &mut arena);
            for ev in &events[..count] {
                if ev.event_id == EventId::NET_CONNECTED.value() {
                    seen = true;
                    assert_eq!(ev.flags, 1);
                    assert!(ev.source_id != 0, "Connected event has zero conn id");
                    assert_eq!(ev.u32_0 as u16, 2302);
                    assert_eq!(ev.payload_len, 16);
                    assert!(ev.payload_offset + ev.payload_len <= arena_used as u32);
                    break;
                }
            }
        })
        .expect("no world is bound");
        if seen {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(
        seen,
        "server never observed NetEvent::Connected via acacia_events_drain"
    );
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
    enter_world(&mut server.world, |_| {
        let mut connections = HashSet::new();
        let mut details = HashSet::new();
        let mut total = 0;
        loop {
            let mut records = [FfiEngineEvent::default(); 7];
            let mut arena = [0u8; 4096];
            let (count, arena_used) = drain_engine_net_events(&mut records, &mut arena);
            if count == 0 {
                break;
            }
            for event in &records[..count] {
                assert_eq!(event.event_id, EventId::NET_ERROR.value());
                assert_eq!(event.flags, 1);
                let detail = engine_event_detail(event, &arena[..arena_used]).to_owned();
                assert!(detail.contains("no loopback endpoint"), "{detail}");
                assert!(connections.insert(event.source_id), "duplicate conn event");
                assert!(details.insert(detail), "detail belonged to another record");
                total += 1;
            }
        }
        assert_eq!(total, BURST);
        assert_eq!(connections.len(), BURST);
        assert_eq!(details.len(), BURST);

        let (again, _) = drain_engine_net_events(&mut [], &mut []);
        assert_eq!(again, 0, "fully drained events must never repeat");
    })
    .expect("no world is bound");
}

#[test]
fn large_burst_delivers_all_events_without_legacy_ffi_cap_and_restart_clears_state() {
    let fabric = LoopbackFabric::new();
    let mut server = boot_app(2321, &fabric);
    server
        .world
        .resource::<NetworkSession>()
        .start_server(addr(2321))
        .unwrap();

    const BURST: usize = 1_027;
    for index in 0..BURST {
        let conn = server
            .world
            .resource::<NetworkSession>()
            .connect(addr(40_000 + index as u16))
            .unwrap();
        assert_ne!(conn.0, 0);
    }
    server.update();
    let snapshot = enter_world(&mut server.world, |_| {
        let mut snapshot = FfiSessionStatus::default();
        assert_eq!(call_session_status(&mut snapshot), StatusCode::Ok as u32);
        assert_eq!(snapshot.engine_events_dropped, 0);

        let mut total = 0;
        let mut records = vec![FfiEngineEvent::default(); 256];
        let mut arena = vec![0u8; 32768];
        loop {
            let (count, _) = drain_engine_net_events(&mut records, &mut arena);
            if count == 0 {
                break;
            }
            total += count;
        }
        assert_eq!(total, BURST);
        assert_eq!(ffi::acacia_net_stop(), StatusCode::Ok as u32);
        snapshot
    })
    .expect("no world is bound");

    server
        .world
        .resource::<NetworkSession>()
        .start_server(addr(2321))
        .unwrap();
    server.update();
    enter_world(&mut server.world, |_| {
        let mut restarted = FfiSessionStatus::default();
        assert_eq!(call_session_status(&mut restarted), StatusCode::Ok as u32);
        assert!(restarted.generation > snapshot.generation);
        assert_eq!(restarted.engine_events_dropped, 0);
        let (count, _) = drain_engine_net_events(&mut [], &mut []);
        assert_eq!(count, 0, "restart must clear prior-generation events");
    })
    .expect("no world is bound");
}

// ---------------------------------------------------------------------------
// 7. Conflict mapping: registering the same type id with two channel kinds
//    returns net_status::Conflict.
// ---------------------------------------------------------------------------

#[test]
fn double_register_with_different_channel_returns_conflict() {
    let fabric = LoopbackFabric::new();
    let mut app = boot_app(2401, &fabric);
    let type_id = ProbeMsg::type_id().value();

    enter_world(&mut app.world, |_| {
        let st1 = ffi::acacia_net_register_send(type_id, ChannelKind::ReliableOrdered as u8);
        assert_eq!(st1, StatusCode::Ok as u32);

        let st2 = ffi::acacia_net_register_send(type_id, ChannelKind::Unreliable as u8);
        assert_eq!(st2, net_status::Conflict);
    })
    .expect("no world is bound");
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

    let type_id = ProbeMsg::type_id().value();
    let channel = ChannelKind::ReliableOrdered as u8;

    enter_world(&mut server.world, |_| {
        assert_eq!(ffi::acacia_net_register_recv(type_id, channel), StatusCode::Ok as u32);
    })
    .expect("no world is bound");

    enter_world(&mut client.world, |_| {
        assert_eq!(ffi::acacia_net_register_send(type_id, channel), StatusCode::Ok as u32);
    })
    .expect("no world is bound");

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
    let payload = acacia_net::core::codec::encode_bounded_value(&msg).unwrap();

    enter_world(&mut client.world, |_| {
        // target_kind = 0 (Single)
        let st = call_rpc_send(type_id, 0, conn.0, &payload);
        assert_eq!(
            st,
            StatusCode::Ok as u32,
            "rpc_send returned non-Ok status {st}; err='{}'",
            read_error()
        );
    })
    .expect("no world is bound");

    // Drain on the server side and assert the payload arrived.
    let mut got_payload: Option<Vec<u8>> = None;
    for _ in 0..200 {
        server.update();
        client.update();

        got_payload = enter_world(&mut server.world, |_| {
            let mut len_out: i32 = 0;
            let st = call_inbox_len(type_id, &mut len_out);
            assert_eq!(st, StatusCode::Ok as u32);
            if len_out == 0 {
                return None;
            }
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
            let st = call_inbox_drain(type_id, &mut records, &mut payload_buf, &mut count, &mut payload_used);
            assert_eq!(st, StatusCode::Ok as u32);
            assert_eq!(count, 1);
            let rec = records[0];
            let off = rec.payload_offset as usize;
            let n = rec.payload_len as usize;
            Some(payload_buf[off..off + n].to_vec())
        })
        .expect("no world is bound");
        if got_payload.is_some() {
            break;
        }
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
    let st = call_rpc_send(0, 2 /* Owner */, 0, &[]);
    assert_eq!(st, StatusCode::InvalidArgument as u32);
    let st = call_rpc_send(0, 3 /* Others */, 0, &[]);
    assert_eq!(st, StatusCode::InvalidArgument as u32);
    let st = call_rpc_send(0, 99 /* invalid */, 0, &[]);
    assert_eq!(st, StatusCode::InvalidArgument as u32);
}

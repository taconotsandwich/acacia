use super::*;
use acacia_net::SessionRole;
use acacia_net::engine::NetMessageEngine;
use acacia_net::engine::NetSessionEngine as _;
use acacia_net::engine::connection_id_raw;

#[test]
fn drain_events_observes_connected_through_engine_queue() {
    let fabric = LoopbackFabric::new();
    let mut server = boot_app(2301, &fabric);
    let mut client = boot_app(2302, &fabric);
    server
        .world
        .resource::<NetSession>()
        .start_authority_at(SessionRole::Server, addr(2301), None)
        .unwrap();

    let _conn = client
        .world
        .resource::<NetSession>()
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
        .resource::<NetSession>()
        .start_authority_at(SessionRole::Server, addr(2311), None)
        .unwrap();

    const BURST: usize = 24;
    for index in 0..BURST {
        let conn = server
            .world
            .resource::<NetSession>()
            .connect(addr(32_000 + index as u16))
            .unwrap();
        assert_ne!(connection_id_raw(conn), 0);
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
        .resource::<NetSession>()
        .start_authority_at(SessionRole::Server, addr(2321), None)
        .unwrap();

    const BURST: usize = 1_027;
    for index in 0..BURST {
        let conn = server
            .world
            .resource::<NetSession>()
            .connect(addr(40_000 + index as u16))
            .unwrap();
        assert_ne!(connection_id_raw(conn), 0);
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
        .resource::<NetSession>()
        .start_authority_at(SessionRole::Server, addr(2321), None)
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

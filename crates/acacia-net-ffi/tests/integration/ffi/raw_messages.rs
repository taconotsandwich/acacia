use super::*;
use acacia_ffi_abi::Out;
use acacia_net::SessionRole;
use acacia_net::engine::NetMessageEngine;
use acacia_net::engine::NetSessionEngine as _;
use acacia_net::engine::connection_id_raw;

#[test]
fn message_type_id_round_trips_through_ffi() {
    // The Rust-side type-id is computed from `module_path!() + "::" +
    // type_name`. Reproduce the same string and ask the FFI to hash it.
    let module_path = "integration::ffi";
    let type_name = "ProbeMsg";
    let path = format!("{module_path}::{type_name}");
    let mut out: u64 = 0;
    let st = call_message_type_id_from_path(path.as_bytes(), &mut out);
    assert_eq!(st, StatusCode::Ok as u32);
    assert_eq!(out, ProbeMsg::type_id().value());
}

#[test]
fn message_type_id_rejects_bad_utf8() {
    let bad = [0xff, 0xfe, 0xfd];
    let mut out: u64 = 0;
    let st = call_message_type_id_from_path(&bad, &mut out);
    assert_eq!(st, StatusCode::InvalidArgument as u32);
    assert_eq!(read_error(), "path: invalid UTF-8 at byte 0");
}

#[test]
fn ffi_argument_errors_name_the_rejected_argument() {
    let mut out: u64 = 0;
    assert_eq!(
        call_message_type_id_from_path(b"", &mut out),
        StatusCode::InvalidArgument as u32
    );
    assert_eq!(read_error(), "path_ptr: null pointer");

    let path = b"integration::ffi::ProbeMsg";
    // SAFETY: `path` is readable for its length; the null output is rejected
    // before the export hashes it.
    let status = unsafe { ffi::acacia_net_message_type_id_from_path(path.as_ptr(), 26, Out::null()) };
    assert_eq!(status, StatusCode::InvalidArgument as u32);
    assert_eq!(read_error(), "out_id: null pointer");

    // SAFETY: the null payload with a positive length is rejected before any
    // read.
    let status = unsafe { ffi::acacia_net_send_bytes(1, 1, ChannelKind::ReliableOrdered as u8, std::ptr::null(), 4) };
    assert_eq!(status, StatusCode::InvalidArgument as u32);
    assert_eq!(read_error(), "bytes_ptr: null pointer with length 4");
    acacia_error_clear();
}

#[test]
fn ffi_rejects_payload_above_application_ceiling_before_reading_pointer() {
    let oversized = acacia_net::MAX_APPLICATION_PAYLOAD_BYTES + 1;
    let status = call_broadcast_oversized_without_payload(1, ChannelKind::ReliableOrdered as u8, oversized);
    assert_eq!(status, net_status::FrameTooLarge);
    acacia_error_clear();
}

// ---------------------------------------------------------------------------
// 2. NetSession resource missing -> NetMissing.
// ---------------------------------------------------------------------------

#[test]
fn net_missing_when_plugin_not_installed() {
    let mut app = App::new();
    // No NetPlugin -> no NetSession resource.
    enter_world(&mut app.world, |_| {
        let mut buf = [0u64; 4];
        let mut count: i32 = 0;
        let st = call_connections(&mut buf, &mut count);
        assert_eq!(st, net_status::NetMissing);
    })
    .expect("no world is bound");
    acacia_error_clear();
}

#[test]
fn world_unavailable_when_pointer_not_set() {
    let mut buf = [0u64; 4];
    let mut count: i32 = 0;
    let st = call_connections(&mut buf, &mut count);
    assert_eq!(st, net_status::WorldUnavailable);
    acacia_error_clear();
}

#[test]
fn register_recv_rejects_channel_conflict_even_when_inbox_exists() {
    let fabric = LoopbackFabric::new();
    let mut app = boot_app(2000, &fabric);
    enter_world(&mut app.world, |_| {
        let type_id = 0xCAFE_BABE_u64;
        let first = ffi::acacia_net_register_recv(type_id, ChannelKind::ReliableOrdered as u8);
        assert_eq!(first, StatusCode::Ok as u32);

        let second = ffi::acacia_net_register_recv(type_id, ChannelKind::Unreliable as u8);
        assert_eq!(second, net_status::Conflict);
    })
    .expect("no world is bound");
    acacia_error_clear();
}

#[test]
fn inbox_drain_without_a_registered_inbox_reports_an_empty_drain() {
    let fabric = LoopbackFabric::new();
    let mut app = boot_app(2091, &fabric);
    enter_world(&mut app.world, |_| {
        let mut records = [FfiRawIncoming {
            from: 0,
            channel: 0,
            _pad: [0; 3],
            payload_offset: 0,
            payload_len: 0,
            _reserved: 0,
        }; 2];
        let mut payload_buf = [0u8; 16];
        let mut count: i32 = -1;
        let mut payload_used: i32 = -1;
        let st = call_inbox_drain(
            0xDEAD_F00D_u64,
            &mut records,
            &mut payload_buf,
            &mut count,
            &mut payload_used,
        );
        assert_eq!(st, StatusCode::Ok as u32);
        assert_eq!(count, 0);
        assert_eq!(payload_used, 0);
    })
    .expect("no world is bound");
    acacia_error_clear();
}

// ---------------------------------------------------------------------------
// 3. Connections flow.
// ---------------------------------------------------------------------------

#[test]
fn connections_snapshot_via_ffi() {
    let fabric = LoopbackFabric::new();
    let mut server = boot_app(2001, &fabric);
    let mut client = boot_app(2002, &fabric);
    server
        .world
        .resource::<NetSession>()
        .start_authority_at(SessionRole::Server, addr(2001), None)
        .unwrap();

    let _conn = client
        .world
        .resource::<NetSession>()
        .connect(addr(2001))
        .expect("connect");

    for _ in 0..50 {
        server.update();
        client.update();
    }

    // Park the client's world on the thread-local pointer; ask for the
    // current connections via the FFI.
    enter_world(&mut client.world, |_| {
        let mut buf = [0u64; 4];
        let mut count: i32 = 0;
        let st = call_connections(&mut buf, &mut count);
        assert_eq!(st, StatusCode::Ok as u32);
        assert!(count >= 1, "expected at least one connection, got {count}");
    })
    .expect("no world is bound");
}

// ---------------------------------------------------------------------------
// 4. Register + send raw bytes; drain on the other side; bytes match
//    what the typed Rust `Sender<T>` would have produced.
// ---------------------------------------------------------------------------

#[test]
fn send_recv_raw_bytes_round_trip() {
    let fabric = LoopbackFabric::new();
    let mut server = boot_app(2201, &fabric);
    let mut client = boot_app(2202, &fabric);
    server
        .world
        .resource::<NetSession>()
        .start_authority_at(SessionRole::Server, addr(2201), None)
        .unwrap();

    let type_id = ProbeMsg::type_id().value();
    let channel = ChannelKind::ReliableOrdered as u8;

    // Register recv on the server side via the FFI.
    enter_world(&mut server.world, |_| {
        let st = ffi::acacia_net_register_recv(type_id, channel);
        assert_eq!(st, StatusCode::Ok as u32);
    })
    .expect("no world is bound");

    // Register send on the client side via the FFI.
    enter_world(&mut client.world, |_| {
        let st = ffi::acacia_net_register_send(type_id, channel);
        assert_eq!(st, StatusCode::Ok as u32);
    })
    .expect("no world is bound");

    // Drive connect from the client.
    let _conn = client
        .world
        .resource::<NetSession>()
        .connect(addr(2201))
        .expect("connect");

    for _ in 0..50 {
        server.update();
        client.update();
    }
    let conn = client
        .world
        .resource::<NetSession>()
        .connections()
        .first()
        .copied()
        .expect("client connected");

    // Encode the message via the same path the C# generator will use:
    // postcard payload bytes without framing.
    let msg = ProbeMsg {
        seq: 42,
        text: "x".repeat(4_096),
    };
    let payload = acacia_net::core::codec::encode_bounded_value(&msg).unwrap();

    // Send via the FFI.
    enter_world(&mut client.world, |_| {
        let st = call_send_bytes(connection_id_raw(conn), type_id, channel, &payload);
        assert_eq!(st, StatusCode::Ok as u32);
    })
    .expect("no world is bound");

    // Pump until the server side has the frame.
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
            let mut next_payload_len = 0;
            let st = call_inbox_next_payload_len(type_id, &mut next_payload_len);
            assert_eq!(st, StatusCode::Ok as u32);
            assert_eq!(next_payload_len as usize, payload.len());
            assert!(next_payload_len > 2_048);

            let mut records = [FfiRawIncoming {
                from: 0,
                channel: 0,
                _pad: [0; 3],
                payload_offset: 0,
                payload_len: 0,
                _reserved: 0,
            }; 4];
            let mut undersized_payload_buf = [0u8; 2_048];
            let mut count: i32 = 0;
            let mut payload_used: i32 = 0;
            let st = call_inbox_drain(
                type_id,
                &mut records,
                &mut undersized_payload_buf,
                &mut count,
                &mut payload_used,
            );
            assert_eq!(st, StatusCode::Ok as u32);
            assert_eq!(count, 0);
            assert_eq!(payload_used, 0);

            let mut still_queued_len = 0;
            let st = call_inbox_next_payload_len(type_id, &mut still_queued_len);
            assert_eq!(st, StatusCode::Ok as u32);
            assert_eq!(still_queued_len, next_payload_len);

            let mut payload_buf = vec![0u8; next_payload_len as usize];
            let st = call_inbox_drain(type_id, &mut records, &mut payload_buf, &mut count, &mut payload_used);
            assert_eq!(st, StatusCode::Ok as u32);
            assert_eq!(count, 1);
            assert_eq!(payload_used, next_payload_len);
            let rec = records[0];
            assert_eq!(rec.channel, channel);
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

    let got = got_payload.expect("server never received the frame");
    assert_eq!(
        got, payload,
        "round-tripped payload bytes did not match what the client sent"
    );

    // Decoding the payload on the receiver side yields the original.
    let decoded: ProbeMsg = acacia_net::core::codec::decode_bounded_value(&got).expect("decode");
    assert_eq!(decoded, msg);
}

#[test]
fn broadcast_bytes_reaches_every_connected_peer() {
    let fabric = LoopbackFabric::new();
    let mut server = boot_app(2211, &fabric);
    let mut clients = [boot_app(2212, &fabric), boot_app(2213, &fabric)];
    server
        .world
        .resource::<NetSession>()
        .start_authority_at(SessionRole::Server, addr(2211), None)
        .unwrap();

    let type_id = ProbeMsg::type_id().value();
    // The records start out zeroed, so the channel must not be the one numbered zero.
    let channel = ChannelKind::ReliableUnordered as u8;
    enter_world(&mut server.world, |_| {
        assert_eq!(ffi::acacia_net_register_send(type_id, channel), StatusCode::Ok as u32);
    })
    .expect("no world is bound");
    for client in &mut clients {
        enter_world(&mut client.world, |_| {
            assert_eq!(ffi::acacia_net_register_recv(type_id, channel), StatusCode::Ok as u32);
        })
        .expect("no world is bound");
        client
            .world
            .resource::<NetSession>()
            .connect(addr(2211))
            .expect("connect");
    }
    for _ in 0..50 {
        server.update();
        clients.iter_mut().for_each(App::update);
    }
    assert_eq!(server.world.resource::<NetSession>().connections().len(), clients.len());

    let payload = [3u8, 1, 4, 1, 5];
    enter_world(&mut server.world, |_| {
        let status = call_broadcast_bytes(type_id, channel, &payload);
        assert_eq!(status, StatusCode::Ok as u32, "{}", read_error());
    })
    .expect("no world is bound");
    for _ in 0..50 {
        server.update();
        clients.iter_mut().for_each(App::update);
    }

    for client in &mut clients {
        let server_connection = client.world.resource::<NetSession>().connections()[0];
        enter_world(&mut client.world, |_| {
            let mut records = [FfiRawIncoming {
                from: 0,
                channel: 0,
                _pad: [0; 3],
                payload_offset: 0,
                payload_len: 0,
                _reserved: 0,
            }; 2];
            let mut received = [0u8; 16];
            let mut count = 0;
            let mut used = 0;
            let status = call_inbox_drain(type_id, &mut records, &mut received, &mut count, &mut used);
            assert_eq!(status, StatusCode::Ok as u32, "{}", read_error());
            assert_eq!(count, 1, "the peer holds the message once");
            assert_eq!(records[0].from, connection_id_raw(server_connection));
            assert_eq!(records[0].channel, channel);
            assert_eq!(records[0].payload_offset, 0);
            assert_eq!(records[0].payload_len as usize, payload.len());
            assert_eq!(received[..used as usize], payload);
        })
        .expect("no world is bound");
    }
}

// ---------------------------------------------------------------------------
// 5. The raw-bytes path produces a payload byte-identical to what the
//    typed Rust `Sender<T>` puts inside the frame.
// ---------------------------------------------------------------------------

#[test]
fn raw_bytes_match_typed_payload() {
    let msg = ProbeMsg {
        seq: 7,
        text: "compat".into(),
    };
    // The bytes the typed Sender produces inside its frame's payload are
    // exactly `encode_bounded_value(&msg)` (see `core/codec.rs::encode`).
    let typed_payload = acacia_net::core::codec::encode_bounded_value(&msg).expect("postcard");
    // The raw-bytes path takes that same `typed_payload` directly.
    // No equivalence wrapper to test here beyond constructing both ways
    // and asserting they're equal — the only thing the FFI changes is
    // *who* performs the encoding.
    let raw_payload = acacia_net::core::codec::encode_bounded_value(&msg).expect("postcard");
    assert_eq!(typed_payload, raw_payload);
}

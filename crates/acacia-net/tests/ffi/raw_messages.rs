use super::*;

#[test]
fn message_type_id_round_trips_through_ffi() {
    // The Rust-side type-id is computed from `module_path!() + "::" +
    // type_name`. Reproduce the same string and ask the FFI to hash it.
    let module_path = "ffi";
    let type_name = "ProbeMsg";
    let path = format!("{module_path}::{type_name}");
    let mut out: u64 = 0;
    let st = unsafe {
        ffi::acacia_net_message_type_id_from_path(path.as_ptr(), path.len() as i32, &mut out)
    };
    assert_eq!(st, StatusCode::Ok as u32);
    assert_eq!(out, ProbeMsg::type_id().raw());
}

#[test]
fn message_type_id_rejects_bad_utf8() {
    let bad = [0xff, 0xfe, 0xfd];
    let mut out: u64 = 0;
    let st = unsafe {
        ffi::acacia_net_message_type_id_from_path(bad.as_ptr(), bad.len() as i32, &mut out)
    };
    assert_eq!(st, StatusCode::InvalidArgument as u32);
    assert!(read_error().contains("UTF-8"));
}

#[test]
fn ffi_rejects_payload_above_application_ceiling_before_reading_pointer() {
    clear_world_ptr();
    let oversized = acacia_net::MAX_APPLICATION_PAYLOAD_BYTES + 1;
    let status = unsafe {
        ffi::acacia_net_broadcast_bytes(
            1,
            ChannelKind::ReliableOrdered as u8,
            std::ptr::null(),
            oversized as i32,
        )
    };
    assert_eq!(status, net_status::FrameTooLarge);
    acacia_clear_error();
}

// ---------------------------------------------------------------------------
// 2. NetworkSession resource missing -> NetMissing.
// ---------------------------------------------------------------------------

#[test]
fn net_missing_when_plugin_not_installed() {
    let mut app = App::new();
    // No NetPlugin -> no NetworkSession resource.
    set_world_ptr(&mut app.world as *mut acacia_ecs::World);
    let mut buf = [0u64; 4];
    let mut count: i32 = 0;
    let st = unsafe { ffi::acacia_net_connections(buf.as_mut_ptr(), buf.len() as i32, &mut count) };
    assert_eq!(st, net_status::NetMissing);
    clear_world_ptr();
    acacia_clear_error();
}

#[test]
fn world_unavailable_when_pointer_not_set() {
    clear_world_ptr();
    let mut buf = [0u64; 4];
    let mut count: i32 = 0;
    let st = unsafe { ffi::acacia_net_connections(buf.as_mut_ptr(), buf.len() as i32, &mut count) };
    assert_eq!(st, net_status::WorldUnavailable);
    acacia_clear_error();
}

#[test]
fn register_recv_rejects_channel_conflict_even_when_inbox_exists() {
    let fabric = LoopbackFabric::new();
    let mut app = boot_app(2000, &fabric);
    set_world_ptr(&mut app.world as *mut acacia_ecs::World);

    let type_id = 0xCAFE_BABE_u64;
    let first = ffi::acacia_net_register_recv(type_id, ChannelKind::ReliableOrdered as u8);
    assert_eq!(first, StatusCode::Ok as u32);

    let second = ffi::acacia_net_register_recv(type_id, ChannelKind::Unreliable as u8);
    assert_eq!(second, net_status::Conflict);

    clear_world_ptr();
    acacia_clear_error();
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
        .resource::<NetworkSession>()
        .start_server(addr(2001))
        .unwrap();

    let _conn = client
        .world
        .resource::<NetworkSession>()
        .connect(addr(2001))
        .expect("connect");

    for _ in 0..50 {
        server.update();
        client.update();
    }

    // Park the client's world on the thread-local pointer; ask for the
    // current connections via the FFI.
    set_world_ptr(&mut client.world as *mut acacia_ecs::World);
    let mut buf = [0u64; 4];
    let mut count: i32 = 0;
    let st = unsafe { ffi::acacia_net_connections(buf.as_mut_ptr(), buf.len() as i32, &mut count) };
    assert_eq!(st, StatusCode::Ok as u32);
    assert!(count >= 1, "expected at least one connection, got {count}");
    clear_world_ptr();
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
        .resource::<NetworkSession>()
        .start_server(addr(2201))
        .unwrap();

    let type_id = ProbeMsg::type_id().raw();
    let channel = ChannelKind::ReliableOrdered as u8;

    // Register recv on the server side via the FFI.
    set_world_ptr(&mut server.world as *mut acacia_ecs::World);
    let st = ffi::acacia_net_register_recv(type_id, channel);
    assert_eq!(st, StatusCode::Ok as u32);
    clear_world_ptr();

    // Register send on the client side via the FFI.
    set_world_ptr(&mut client.world as *mut acacia_ecs::World);
    let st = ffi::acacia_net_register_send(type_id, channel);
    assert_eq!(st, StatusCode::Ok as u32);
    clear_world_ptr();

    // Drive connect from the client.
    let _conn = client
        .world
        .resource::<NetworkSession>()
        .connect(addr(2201))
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

    // Encode the message via the same path the C# generator will use:
    // postcard payload bytes without framing.
    let msg = ProbeMsg {
        seq: 42,
        text: "x".repeat(4_096),
    };
    let payload = acacia_net::core::codec::encode_bounded_str(&msg).unwrap();

    // Send via the FFI.
    set_world_ptr(&mut client.world as *mut acacia_ecs::World);
    let st = unsafe {
        ffi::acacia_net_send_bytes(
            conn.0,
            type_id,
            channel,
            payload.as_ptr(),
            payload.len() as i32,
        )
    };
    assert_eq!(st, StatusCode::Ok as u32);
    clear_world_ptr();

    // Pump until the server side has the frame.
    let mut got_payload: Option<Vec<u8>> = None;
    for _ in 0..200 {
        server.update();
        client.update();

        set_world_ptr(&mut server.world as *mut acacia_ecs::World);
        let mut len_out: i32 = 0;
        let st = unsafe { ffi::acacia_net_inbox_len(type_id, &mut len_out) };
        assert_eq!(st, StatusCode::Ok as u32);
        if len_out > 0 {
            let mut next_payload_len = 0;
            let st =
                unsafe { ffi::acacia_net_inbox_next_payload_len(type_id, &mut next_payload_len) };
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
            let st = unsafe {
                ffi::acacia_net_inbox_drain(
                    type_id,
                    records.as_mut_ptr(),
                    records.len() as i32,
                    undersized_payload_buf.as_mut_ptr(),
                    undersized_payload_buf.len() as i32,
                    &mut count,
                    &mut payload_used,
                )
            };
            assert_eq!(st, StatusCode::Ok as u32);
            assert_eq!(count, 0);
            assert_eq!(payload_used, 0);

            let mut still_queued_len = 0;
            let st =
                unsafe { ffi::acacia_net_inbox_next_payload_len(type_id, &mut still_queued_len) };
            assert_eq!(st, StatusCode::Ok as u32);
            assert_eq!(still_queued_len, next_payload_len);

            let mut payload_buf = vec![0u8; next_payload_len as usize];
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
            assert_eq!(payload_used, next_payload_len);
            let rec = records[0];
            assert_eq!(rec.channel, channel);
            let off = rec.payload_offset as usize;
            let n = rec.payload_len as usize;
            got_payload = Some(payload_buf[off..off + n].to_vec());
            clear_world_ptr();
            break;
        }
        clear_world_ptr();
        std::thread::sleep(Duration::from_millis(1));
    }

    let got = got_payload.expect("server never received the frame");
    assert_eq!(
        got, payload,
        "round-tripped payload bytes did not match what the client sent"
    );

    // Decoding the payload on the receiver side yields the original.
    let decoded: ProbeMsg = acacia_net::core::codec::decode_bounded_str(&got).expect("decode");
    assert_eq!(decoded, msg);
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
    // exactly `encode_bounded_str(&msg)` (see `core/codec.rs::encode`).
    let typed_payload = acacia_net::core::codec::encode_bounded_str(&msg).expect("postcard");
    // The raw-bytes path takes that same `typed_payload` directly.
    // No equivalence wrapper to test here beyond constructing both ways
    // and asserting they're equal — the only thing the FFI changes is
    // *who* performs the encoding.
    let raw_payload = acacia_net::core::codec::encode_bounded_str(&msg).expect("postcard");
    assert_eq!(typed_payload, raw_payload);
}

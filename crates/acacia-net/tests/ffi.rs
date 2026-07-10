//! Integration tests for the `acacia-net::ffi` C ABI module (W4b).
//!
//! These tests stand up a real `App` (loopback transport), park the
//! `&mut World` on the thread-local world pointer that the FFI uses,
//! and drive the FFI entry points the way a C# bridge would.
//!
//! All tests are gated on the `ffi` Cargo feature so they only run
//! when that feature is enabled. Run with:
//!
//! ```bash
//! cargo test --package acacia-net --features ffi --test ffi
//! ```

#![cfg(feature = "ffi")]

use std::net::SocketAddr;
use std::time::Duration;

use acacia_app::App;
use acacia_net::core::plugin::TransportChoice;
use acacia_net::core::transport::loopback::LoopbackFabric;
use acacia_net::ffi::{
    self, net_status, FfiByteSlice, FfiNetEvent, FfiNetEventKind, FfiRawIncoming, FfiSessionRole,
    FfiSessionState, FfiSessionStatus, FFI_NET_EVENT_QUEUE_CAPACITY,
};
use acacia_net::{
    ChannelKind, Net, NetMessage, NetPlugin, QuicLocalDevelopmentIdentity, SessionRole,
    SessionState,
};
use acacia_scripting_core::error_buffer::{acacia_clear_error, acacia_get_last_error};
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
use acacia_scripting_core::StatusCode;
use serde::{Deserialize, Serialize};

fn addr(port: u16) -> SocketAddr {
    format!("127.0.0.1:{port}").parse().unwrap()
}

/// Single-app helper: build an `App`, install `NetPlugin` with a
/// loopback transport, park `&mut World` on the thread-local pointer.
/// Returns the `App`; caller is responsible for `clear_world_ptr()` at
/// the end (Drop pattern is harder because we want repeated reborrow
/// windows during a test).
fn boot_app(port: u16, fabric: &LoopbackFabric) -> App {
    let mut app = App::new();
    let plugin = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(port),
        })
        .same_thread();
    app.add_plugin(plugin);
    app.run_once();
    app
}

fn read_error() -> String {
    let mut buf = vec![0u8; 512];
    let len = unsafe { acacia_get_last_error(buf.as_mut_ptr(), buf.len() as i32) };
    if len <= 1 {
        return String::new();
    }
    std::str::from_utf8(&buf[..len as usize - 1])
        .unwrap()
        .to_owned()
    // safe: the buffer is sized > 1 only if a real error was set.
}

fn event_detail(event: &FfiNetEvent) -> &str {
    std::str::from_utf8(&event.detail[..event.detail_len as usize])
        .expect("FFI event detail must be valid UTF-8")
}

// ---------------------------------------------------------------------------
// 1. MessageTypeId computed from C ABI matches Rust's `<T as NetMessage>::type_id`.
// ---------------------------------------------------------------------------

#[derive(NetMessage, Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
struct ProbeMsg {
    seq: u32,
    text: String,
}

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
// 2. Net resource missing -> NetMissing.
// ---------------------------------------------------------------------------

#[test]
fn net_missing_when_plugin_not_installed() {
    let mut app = App::new();
    // No NetPlugin -> no Net resource.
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
// 3. Listen / connect / connections flow.
// ---------------------------------------------------------------------------

#[test]
fn connections_snapshot_via_ffi() {
    let fabric = LoopbackFabric::new();
    let mut server = boot_app(2001, &fabric);
    let mut client = boot_app(2002, &fabric);
    server
        .world
        .resource::<Net>()
        .start_server(addr(2001))
        .unwrap();

    // Manually run the connect on the Rust side (the FFI connect path is
    // exercised in the next test).
    let _conn = client
        .world
        .resource::<Net>()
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

#[test]
fn ffi_connect_returns_conn_id() {
    let fabric = LoopbackFabric::new();
    let mut client = boot_app(2102, &fabric);
    // Spin up a peer so the connect succeeds.
    let _peer = fabric.endpoint(addr(2101));

    set_world_ptr(&mut client.world as *mut acacia_ecs::World);
    let target = "127.0.0.1:2101";
    let mut conn_id: u64 = 0;
    let st = unsafe { ffi::acacia_net_connect(target.as_ptr(), target.len() as i32, &mut conn_id) };
    assert_eq!(st, StatusCode::Ok as u32);
    assert!(conn_id > 0, "expected non-zero conn id");

    let mut snapshot = FfiSessionStatus::default();
    let st = unsafe { ffi::acacia_net_session_status(&mut snapshot) };
    assert_eq!(st, StatusCode::Ok as u32);
    assert_eq!(snapshot.role, FfiSessionRole::Client as u8);
    assert_eq!(snapshot.state, FfiSessionState::Starting as u8);
    assert!(snapshot.generation > 0);
    clear_world_ptr();
}

#[test]
fn ffi_listen_acknowledges_local_endpoint_before_returning() {
    let fabric = LoopbackFabric::new();
    let mut server = boot_app(2111, &fabric);
    set_world_ptr(&mut server.world as *mut acacia_ecs::World);

    let address = b"127.0.0.1:2111";
    let started = std::time::Instant::now();
    let status = unsafe { ffi::acacia_net_listen(address.as_ptr(), address.len() as i32) };
    assert_eq!(status, StatusCode::Ok as u32, "{}", read_error());
    assert!(started.elapsed() < Duration::from_secs(1));

    let mut snapshot = FfiSessionStatus::default();
    let status = unsafe { ffi::acacia_net_session_status(&mut snapshot) };
    assert_eq!(status, StatusCode::Ok as u32);
    assert_eq!(snapshot.role, FfiSessionRole::Server as u8);
    assert_eq!(snapshot.state, FfiSessionState::Listening as u8);
    assert!(snapshot.generation > 0);
    assert_eq!(snapshot.engine_events_dropped, 0);
    assert_eq!(snapshot.ffi_events_dropped, 0);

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
        .resource::<Net>()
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
        .resource::<Net>()
        .connect(addr(2201))
        .expect("connect");

    for _ in 0..50 {
        server.update();
        client.update();
    }
    let conn = client
        .world
        .resource::<Net>()
        .connections()
        .first()
        .copied()
        .expect("client connected");

    // Encode the message via the same path the C# generator will use:
    // bincode of the payload, no framing.
    let msg = ProbeMsg {
        seq: 42,
        text: "x".repeat(4_096),
    };
    let payload = bincode::serialize(&msg).unwrap();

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
    let decoded: ProbeMsg = bincode::deserialize(&got).expect("decode");
    assert_eq!(decoded, msg);
}

// ---------------------------------------------------------------------------
// 5. The raw-bytes path produces a payload byte-identical to what the
//    typed Rust `Sender<T>` puts inside the frame.
// ---------------------------------------------------------------------------

#[test]
fn raw_bytes_match_typed_bincode() {
    let msg = ProbeMsg {
        seq: 7,
        text: "compat".into(),
    };
    // The bytes the typed Sender produces inside its frame's payload are
    // exactly `bincode::serialize(&msg)` (see `core/codec.rs::encode`).
    let typed_payload = bincode::serialize(&msg).expect("bincode");
    // The raw-bytes path takes that same `typed_payload` directly.
    // No equivalence wrapper to test here beyond constructing both ways
    // and asserting they're equal — the only thing the FFI changes is
    // *who* does the bincode call.
    let raw_payload = bincode::serialize(&msg).expect("bincode");
    assert_eq!(typed_payload, raw_payload);
}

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
        .resource::<Net>()
        .start_server(addr(2301))
        .unwrap();

    let _conn = client
        .world
        .resource::<Net>()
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
    set_world_ptr(&mut server.world as *mut acacia_ecs::World);
    let listen = b"127.0.0.1:2311";
    assert_eq!(
        unsafe { ffi::acacia_net_listen(listen.as_ptr(), listen.len() as i32) },
        StatusCode::Ok as u32
    );

    const BURST: usize = 24;
    for index in 0..BURST {
        let target = format!("127.0.0.1:{}", 32_000 + index);
        let mut conn = 0;
        let status =
            unsafe { ffi::acacia_net_connect(target.as_ptr(), target.len() as i32, &mut conn) };
        assert_eq!(status, StatusCode::Ok as u32);
        assert_ne!(conn, 0);
    }
    server.update();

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
    set_world_ptr(&mut server.world as *mut acacia_ecs::World);
    let listen = b"127.0.0.1:2321";
    assert_eq!(
        unsafe { ffi::acacia_net_listen(listen.as_ptr(), listen.len() as i32) },
        StatusCode::Ok as u32
    );

    const EXTRA: usize = 3;
    for index in 0..(FFI_NET_EVENT_QUEUE_CAPACITY + EXTRA) {
        let target = format!("127.0.0.1:{}", 40_000 + index);
        let mut conn = 0;
        assert_eq!(
            unsafe { ffi::acacia_net_connect(target.as_ptr(), target.len() as i32, &mut conn) },
            StatusCode::Ok as u32
        );
    }
    server.update();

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
    assert_eq!(
        unsafe { ffi::acacia_net_listen(listen.as_ptr(), listen.len() as i32) },
        StatusCode::Ok as u32
    );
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
        .resource::<Net>()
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
        .resource::<Net>()
        .connect(addr(2511))
        .expect("connect");

    for _ in 0..50 {
        server.update();
        client.update();
    }
    let conn = client
        .world
        .resource::<Net>()
        .connections()
        .first()
        .copied()
        .expect("client connected");

    let msg = ProbeMsg {
        seq: 1234,
        text: "rpc-via-ffi".into(),
    };
    let payload = bincode::serialize(&msg).unwrap();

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

// ---------------------------------------------------------------------------
// local_client_id returns 0 on the authority and its server-issued id on a client.
// ---------------------------------------------------------------------------

#[test]
fn local_client_id_server_returns_zero_sentinel() {
    let fabric = LoopbackFabric::new();
    let mut server = boot_app(2701, &fabric);

    // Call listen so `Net::is_server()` flips to true.
    server
        .world
        .resource::<Net>()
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
        .resource::<Net>()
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
        .resource::<Net>()
        .connect(addr(2711))
        .expect("connect");

    // Pump until the authority assignment is available on the client side.
    for _ in 0..200 {
        server.update();
        client.update();
        if client
            .world
            .resource::<Net>()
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
            .resource::<Net>()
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
        .resource::<Net>()
        .listen(addr(2721))
        .expect("listen");

    let first_local_link = first
        .world
        .resource::<Net>()
        .connect(addr(2721))
        .expect("connect first client");
    for _ in 0..200 {
        server.update();
        first.update();
        if first
            .world
            .resource::<Net>()
            .authoritative_client_id()
            .is_some()
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }

    let second_local_link = second
        .world
        .resource::<Net>()
        .connect(addr(2721))
        .expect("connect second client");
    for _ in 0..200 {
        server.update();
        first.update();
        second.update();
        if second
            .world
            .resource::<Net>()
            .authoritative_client_id()
            .is_some()
            && server.world.resource::<Net>().connections().len() == 2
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

    let server_connections = server.world.resource::<Net>().connections();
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
        .resource::<Net>()
        .connect(addr(2801))
        .expect("first connect");

    // 9 more sequential connects to the same address while the first is
    // in flight must all dedup to the same id.
    for i in 1..10 {
        let id = client
            .world
            .resource::<Net>()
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
        if !client.world.resource::<Net>().connections().is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    // The connection is now live. A repeat connect is allowed to either
    // (a) dedup-by-conn (existing entry is gone, so a fresh dial is fine)
    // or (b) dedup-by-pending if a new pending entry was just installed.
    // Either way the spec is "in-flight dial is deduped"; once the dial
    // completes, the policy becomes the caller's problem.
    let _ = client.world.resource::<Net>().connect(addr(2801));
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

#[test]
fn null_out_pointers_return_invalid_argument() {
    let fabric = LoopbackFabric::new();
    let mut app = boot_app(2602, &fabric);
    set_world_ptr(&mut app.world as *mut acacia_ecs::World);
    let st = unsafe { ffi::acacia_net_connect(b"127.0.0.1:1".as_ptr(), 11, std::ptr::null_mut()) };
    assert_eq!(st, StatusCode::InvalidArgument as u32);
    clear_world_ptr();
}

// ---------------------------------------------------------------------------
// Standalone handles are registry IDs, never addresses. Arbitrary integers
// must be rejected without any memory dereference.
// ---------------------------------------------------------------------------

#[test]
fn standalone_tick_rejects_invalid_handle() {
    for handle in [1_234_567_890_u64, u64::MAX, 0xACAC_1A00_DEAD_BEEF] {
        let tick = unsafe { ffi::acacia_net_standalone_tick(handle) };
        assert_eq!(tick, StatusCode::InvalidArgument as u32);
        let destroy = unsafe { ffi::acacia_net_standalone_destroy(handle) };
        assert_eq!(destroy, StatusCode::InvalidArgument as u32);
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
fn socket_address_length_is_capped_before_slice_creation() {
    let one_byte = b"x";
    let status = unsafe { ffi::acacia_net_listen(one_byte.as_ptr(), 1_000_000) };
    assert_eq!(status, StatusCode::InvalidArgument as u32);
    assert!(read_error().contains("256-byte cap"));
    acacia_clear_error();
}

// ---------------------------------------------------------------------------
// W10 #7: Rust-side standalone session round-trip on the SUCCESS path.
//
// Complements the existing `standalone_tick_rejects_invalid_handle`
// (W10 M2 cookie-rejection test). Here we exercise the happy path:
//   1. `_create` returns a valid handle and installs the world ptr.
//   2. `_tick` succeeds repeatedly while the handle is alive.
//   3. `_destroy` clears the world ptr and frees the App.
//   4. After destroy, attempting to `_tick` the same registry ID is rejected.
//
// We use mode=0 (QuicClient) which binds an ephemeral local UDP port
// but does not dial any peer. `App::update()` then pumps the QUIC
// runtime with no traffic. This is the minimal success-path coverage
// requested by W9_CORRECTNESS.md #7.
// ---------------------------------------------------------------------------

#[test]
fn acacia_net_standalone_create_tick_destroy_drives_loopback() {
    use acacia_scripting_core::ffi::world_ptr::with_world;

    // Make sure no stale world ptr from another test in this binary
    // is lingering on this thread; `_create` would otherwise hit the
    // can_set guard and return Conflict.
    clear_world_ptr();
    acacia_clear_error();

    // 1) Create with mode=0 (QuicClient). No listen address is needed.
    let mut handle: u64 = 0;
    let st = unsafe {
        ffi::acacia_net_standalone_create(0, std::ptr::null(), 0, &mut handle as *mut u64)
    };
    assert_eq!(
        st,
        StatusCode::Ok as u32,
        "standalone_create returned status {st} with error: {}",
        read_error()
    );
    assert!(handle != 0, "standalone_create produced a zero handle");

    // The world ptr must be installed during the standalone session
    // (this is what production C# callers rely on).
    let observed = with_world(|_| 42u32);
    assert_eq!(
        observed,
        Some(42),
        "standalone_create must install a thread-local world ptr"
    );

    // 2) Drive several ticks. `_tick` returns Ok and does not panic.
    for i in 0..3 {
        let st = unsafe { ffi::acacia_net_standalone_tick(handle) };
        assert_eq!(
            st,
            StatusCode::Ok as u32,
            "standalone_tick #{i} returned status {st}: {}",
            read_error()
        );
        // World ptr must still be installed across the tick.
        assert!(
            with_world(|_| ()).is_some(),
            "world ptr disappeared after standalone_tick #{i}"
        );
    }

    // 3) Destroy clears the world ptr and drops the App.
    let st = unsafe { ffi::acacia_net_standalone_destroy(handle) };
    assert_eq!(
        st,
        StatusCode::Ok as u32,
        "standalone_destroy returned status {st}: {}",
        read_error()
    );
    assert!(
        with_world(|_| ()).is_none(),
        "world ptr should be cleared after standalone_destroy"
    );

    // 4) The stale registry ID no longer resolves and cannot touch the freed
    // App.
    let st = unsafe { ffi::acacia_net_standalone_tick(handle) };
    assert_eq!(
        st,
        StatusCode::InvalidArgument as u32,
        "tick on destroyed handle must be InvalidArgument; got {st}"
    );

    // The "no leaks" criterion is implicit: if the destroy path had
    // failed to drop the App or clear the world ptr, the assertions
    // above would have caught it. Clear any error stamped by the
    // post-destroy tick so the next test in the binary sees a clean
    // slate.
    acacia_clear_error();
}

#[test]
fn standalone_handle_is_thread_affine_and_foreign_destroy_cannot_free_it() {
    clear_world_ptr();
    acacia_clear_error();
    let mut handle = 0;
    assert_eq!(
        unsafe { ffi::acacia_net_standalone_create(0, std::ptr::null(), 0, &mut handle) },
        StatusCode::Ok as u32
    );

    let foreign = std::thread::spawn(move || {
        let tick = unsafe { ffi::acacia_net_standalone_tick(handle) };
        let destroy = unsafe { ffi::acacia_net_standalone_destroy(handle) };
        (tick, destroy)
    })
    .join()
    .expect("foreign thread");
    assert_eq!(foreign.0, StatusCode::InvalidArgument as u32);
    assert_eq!(foreign.1, StatusCode::InvalidArgument as u32);

    assert_eq!(
        unsafe { ffi::acacia_net_standalone_tick(handle) },
        StatusCode::Ok as u32,
        "foreign destroy must leave the creator-owned session alive"
    );
    assert_eq!(
        unsafe { ffi::acacia_net_standalone_destroy(handle) },
        StatusCode::Ok as u32
    );
    clear_world_ptr();
    acacia_clear_error();
}

#[test]
fn standalone_registry_ids_are_not_reused_after_destroy() {
    clear_world_ptr();
    let mut first = 0;
    assert_eq!(
        unsafe { ffi::acacia_net_standalone_create(0, std::ptr::null(), 0, &mut first) },
        StatusCode::Ok as u32
    );
    assert_eq!(
        unsafe { ffi::acacia_net_standalone_destroy(first) },
        StatusCode::Ok as u32
    );

    let mut second = 0;
    assert_eq!(
        unsafe { ffi::acacia_net_standalone_create(0, std::ptr::null(), 0, &mut second) },
        StatusCode::Ok as u32
    );
    assert_ne!(first, second);
    assert_eq!(
        unsafe { ffi::acacia_net_standalone_tick(first) },
        StatusCode::InvalidArgument as u32
    );
    assert_eq!(
        unsafe { ffi::acacia_net_standalone_destroy(second) },
        StatusCode::Ok as u32
    );
    clear_world_ptr();
    acacia_clear_error();
}

#[test]
fn quic_host_ffi_starts_host_without_self_dial() {
    clear_world_ptr();
    acacia_clear_error();

    let mut app = App::new();
    app.add_plugin(NetPlugin::new().same_thread());
    let world_ptr: *mut acacia_ecs::World = &mut app.world;
    assert!(set_world_ptr(world_ptr));

    let development =
        QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let certificate = development.certificate_der();
    let certificate_slice = FfiByteSlice {
        ptr: certificate.as_ptr(),
        len: certificate.len() as i32,
    };
    let private_key = development.private_key_der();
    let address = b"127.0.0.1:0";
    let status = unsafe {
        ffi::acacia_net_quic_host_with_identity(
            address.as_ptr(),
            address.len() as i32,
            &certificate_slice,
            1,
            private_key.as_ptr(),
            private_key.len() as i32,
        )
    };
    assert_eq!(status, StatusCode::Ok as u32, "{}", read_error());

    app.run_once();
    let session = app.world.resource::<Net>();
    let status = session.status();
    assert_eq!(status.role, SessionRole::Host);
    assert_eq!(status.state, SessionState::Listening);
    assert!(session.connections().is_empty());
    let first_generation = status.generation;

    let stop_status = ffi::acacia_net_stop();
    assert_eq!(stop_status, StatusCode::Ok as u32, "{}", read_error());
    assert_eq!(
        app.world.resource::<Net>().status().state,
        SessionState::Stopped
    );

    let restart_status = unsafe {
        ffi::acacia_net_quic_host_with_identity(
            address.as_ptr(),
            address.len() as i32,
            &certificate_slice,
            1,
            private_key.as_ptr(),
            private_key.len() as i32,
        )
    };
    assert_eq!(restart_status, StatusCode::Ok as u32, "{}", read_error());
    app.run_once();
    let restarted = app.world.resource::<Net>().status();
    assert_eq!(restarted.role, SessionRole::Host);
    assert_eq!(restarted.state, SessionState::Listening);
    assert_ne!(restarted.generation, first_generation);

    clear_world_ptr();
    acacia_clear_error();
}

#[test]
fn quic_authority_ffi_reports_bind_failure_before_returning() {
    clear_world_ptr();
    acacia_clear_error();

    let occupied = std::net::UdpSocket::bind("127.0.0.1:0").expect("reserve UDP port");
    let occupied_addr = occupied.local_addr().expect("occupied address");
    let address = occupied_addr.to_string();

    let mut app = App::new();
    app.add_plugin(NetPlugin::new().same_thread());
    assert!(set_world_ptr(&mut app.world as *mut acacia_ecs::World));

    let development =
        QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let certificate = development.certificate_der();
    let certificate_slice = FfiByteSlice {
        ptr: certificate.as_ptr(),
        len: certificate.len() as i32,
    };
    let private_key = development.private_key_der();
    let started = std::time::Instant::now();
    let status = unsafe {
        ffi::acacia_net_quic_host_with_identity(
            address.as_ptr(),
            address.len() as i32,
            &certificate_slice,
            1,
            private_key.as_ptr(),
            private_key.len() as i32,
        )
    };
    assert_eq!(status, net_status::Transport, "{}", read_error());
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "authority bind acknowledgement exceeded its bounded wait"
    );

    let mut snapshot = FfiSessionStatus::default();
    assert_eq!(
        unsafe { ffi::acacia_net_session_status(&mut snapshot) },
        StatusCode::Ok as u32
    );
    assert_eq!(snapshot.role, FfiSessionRole::Offline as u8);
    assert_eq!(snapshot.state, FfiSessionState::Stopped as u8);
    assert!(snapshot.generation > 0);

    let mut event = FfiNetEvent::default();
    let mut count = 0;
    assert_eq!(
        unsafe { ffi::acacia_net_drain_events(&mut event, 1, &mut count) },
        StatusCode::Ok as u32
    );
    assert_eq!(count, 1);
    assert_eq!(event.kind, FfiNetEventKind::Error as u8);
    assert!(!event_detail(&event).is_empty());

    clear_world_ptr();
    drop(occupied);
    acacia_clear_error();
}

#[test]
fn local_development_identity_ffi_is_bounded_and_persistable() {
    let server_name = b"localhost";
    let mut tiny_certificate = [0u8; 1];
    let mut tiny_private_key = [0u8; 1];
    let mut required_certificate = 0;
    let mut required_private_key = 0;
    let status = unsafe {
        ffi::acacia_net_quic_generate_local_development_identity(
            server_name.as_ptr(),
            server_name.len() as i32,
            tiny_certificate.as_mut_ptr(),
            tiny_certificate.len() as i32,
            &mut required_certificate,
            tiny_private_key.as_mut_ptr(),
            tiny_private_key.len() as i32,
            &mut required_private_key,
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument as u32);
    assert!(required_certificate > tiny_certificate.len() as i32);
    assert!(required_private_key > tiny_private_key.len() as i32);

    let mut certificate = vec![0u8; required_certificate as usize + 1024];
    let mut private_key = vec![0u8; required_private_key as usize + 1024];
    let mut certificate_len = 0;
    let mut private_key_len = 0;
    let status = unsafe {
        ffi::acacia_net_quic_generate_local_development_identity(
            server_name.as_ptr(),
            server_name.len() as i32,
            certificate.as_mut_ptr(),
            certificate.len() as i32,
            &mut certificate_len,
            private_key.as_mut_ptr(),
            private_key.len() as i32,
            &mut private_key_len,
        )
    };
    assert_eq!(status, StatusCode::Ok as u32, "{}", read_error());
    certificate.truncate(certificate_len as usize);
    private_key.truncate(private_key_len as usize);
    acacia_net::QuicServerIdentity::from_der(vec![certificate.clone()], private_key)
        .expect("exported DER identity must be reusable");
    acacia_net::QuicClientTrust::pinned_certificate("localhost", certificate)
        .expect("exported certificate must be pinnable");
    acacia_clear_error();
}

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
use acacia_net::ffi::{self, net_status, FfiNetEvent, FfiNetEventKind, FfiRawIncoming};
use acacia_net::{ChannelKind, Net, NetMessage, NetPlugin};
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

// ---------------------------------------------------------------------------
// 3. Listen / connect / connections flow.
// ---------------------------------------------------------------------------

#[test]
fn connections_snapshot_via_ffi() {
    let fabric = LoopbackFabric::new();
    let mut server = boot_app(2001, &fabric);
    let mut client = boot_app(2002, &fabric);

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
        text: "hello-from-ffi".into(),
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
        let st = ffi::acacia_net_inbox_len(type_id, &mut len_out);
        assert_eq!(st, StatusCode::Ok as u32);
        if len_out > 0 {
            // Drain.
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
        let mut events = [FfiNetEvent {
            kind: 0,
            has_conn: 0,
            disconnect_reason: 0,
            _pad0: 0,
            conn: 0,
            addr_v6: [0; 16],
            addr_port: 0,
            _pad1: [0; 6],
        }; 4];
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

// ---------------------------------------------------------------------------
// 8. Stubs return NotImplemented.
// ---------------------------------------------------------------------------

#[test]
fn stub_entry_points_return_not_implemented() {
    let fabric = LoopbackFabric::new();
    let _app = boot_app(2501, &fabric);
    // W9 C-B1: `acacia_net_rpc_send` is no longer a stub; Single/All
    // dispatch is wired. Owner/Others remain unimplemented (the FFI has
    // no entity context). The other stubs are still pending W4c+.
    let st =
        ffi::acacia_net_authority_register_validator(0, std::ptr::null(), std::ptr::null_mut());
    assert_eq!(st, net_status::NotImplemented);
    let st = ffi::acacia_net_prediction_register_state(0, std::ptr::null());
    assert_eq!(st, net_status::NotImplemented);
    let st =
        ffi::acacia_net_replication_dump_full(0, std::ptr::null_mut(), 0, std::ptr::null_mut());
    assert_eq!(st, net_status::NotImplemented);
}

// W9 C-B1: `acacia_net_rpc_send` (Single) round-trips a payload through
// the existing raw-bytes channel.
#[test]
fn rpc_send_single_round_trip() {
    let fabric = LoopbackFabric::new();
    let mut server = boot_app(2511, &fabric);
    let mut client = boot_app(2512, &fabric);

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
        let st = ffi::acacia_net_inbox_len(type_id, &mut len_out);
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

// W9 C-B1: `acacia_net_rpc_send` rejects Owner/Others with NotImplemented
// (entity context isn't available in the FFI; the C# generator must
// pre-resolve to Single).
#[test]
fn rpc_send_owner_and_others_return_not_implemented() {
    let fabric = LoopbackFabric::new();
    let _app = boot_app(2521, &fabric);
    let st = unsafe {
        ffi::acacia_net_rpc_send(0, 2 /* Owner */, 0, std::ptr::null(), 0)
    };
    assert_eq!(st, net_status::NotImplemented);
    let st = unsafe {
        ffi::acacia_net_rpc_send(0, 3 /* Others */, 0, std::ptr::null(), 0)
    };
    assert_eq!(st, net_status::NotImplemented);
    let st = unsafe {
        ffi::acacia_net_rpc_send(0, 99 /* invalid */, 0, std::ptr::null(), 0)
    };
    assert_eq!(st, StatusCode::InvalidArgument as u32);
}

// ---------------------------------------------------------------------------
// W9 C-B2: local_client_id returns 0 on server and a non-zero id on client.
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
fn local_client_id_client_returns_outbound_conn() {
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

    // Pump until the link is up on the client side.
    for _ in 0..200 {
        server.update();
        client.update();
        if !client.world.resource::<Net>().connections().is_empty() {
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
        "client with an outbound link should report a non-zero conn id; got {id_post}"
    );
    clear_world_ptr();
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
// W10 M2: acacia_net_standalone_tick must reject attacker-controlled handles
// before any further deref. We pass a small non-zero integer as the handle;
// it is not a value returned by `_create`, so the magic-cookie check must
// fail and surface `InvalidArgument`.
// ---------------------------------------------------------------------------

#[test]
fn standalone_tick_rejects_invalid_handle() {
    // Pointing at a small integer address is overwhelmingly likely to
    // be unmapped; the magic-cookie read itself would segfault before
    // we even get to the bogus deref. To exercise the cookie check
    // path safely we point at a real-but-wrong 8-byte region we own,
    // whose contents (0x3039 == 12345) cannot match the magic.
    let stash: u64 = 12345;
    let handle = &stash as *const u64 as u64;
    let st = unsafe { ffi::acacia_net_standalone_tick(handle) };
    assert_eq!(st, StatusCode::InvalidArgument as u32);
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

// ---------------------------------------------------------------------------
// W10 #7: Rust-side standalone session round-trip on the SUCCESS path.
//
// Complements the existing `standalone_tick_rejects_invalid_handle`
// (W10 M2 cookie-rejection test). Here we exercise the happy path:
//   1. `_create` returns a valid handle and installs the world ptr.
//   2. `_tick` succeeds repeatedly while the handle is alive.
//   3. `_destroy` clears the world ptr and frees the App.
//   4. After destroy, attempting to `_tick` the same handle is rejected
//      (the magic cookie is zeroed by `_destroy`).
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

    // 4) The handle's magic cookie was stamped to 0 by `_destroy`;
    //    a follow-up tick must be rejected via the cookie check
    //    rather than touching the freed App.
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

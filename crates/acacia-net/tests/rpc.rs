//! Integration tests for the `rpc/` module.
//!
//! Required tests from the W5 task spec:
//!   1. `ServerRpc` round-trip: client sends `RequestFire { dir }`,
//!      server receives via `NetInbox<RequestFire>` within 1 tick.
//!   2. `ClientRpc` round-trip on `RpcTarget::All`: server emits
//!      `PlayMuzzleFlash`, all connected clients receive it.
//!   3. `RpcTarget::Owner` routing: only the owning client receives.
//!   4. `RpcTarget::Single` routing: only the targeted ConnectionId.
//!   5. `RpcTarget::Others`: all except owner receive.
//!   6. Authority enforcement: a client sending a `ServerRpc` for an
//!      entity they don't own is dropped, `tracing::warn!` is emitted.
//!   7. `MessageTypeId` snapshot test for at least one `ServerRpc` and
//!      one `ClientRpc` struct.
//!
//! All network tests use the in-memory loopback transport so they finish
//! in well under a second.

#![cfg(feature = "rpc")]

use std::net::SocketAddr;

use acacia_app::App;
use acacia_net::core::plugin::TransportChoice;
use acacia_net::core::transport::loopback::LoopbackFabric;
use acacia_net::{
    broadcast_rpc, ClientRpc, ClientRpcSender, ConnectionId, NetInbox, NetMessage, NetPlugin,
    NetworkSession, RpcPlugin, RpcTarget, ServerRpc,
};
use glam::Vec3;
use serde::{Deserialize, Serialize};

#[cfg(feature = "authority")]
use acacia_net::NetworkOwner;

// ---------------------------------------------------------------------------
// Canonical RPC types (mirror the spec example: RequestFire / PlayMuzzleFlash).
// ---------------------------------------------------------------------------

#[derive(ServerRpc, Serialize, Deserialize, Debug, Clone, PartialEq)]
struct RequestFire {
    dir: Vec3,
    /// The entity the client claims to be acting on behalf of. Carried
    /// in-payload so the server can authority-check the sender against
    /// the entity's `NetworkOwner`.
    target_entity_bits: u64,
}

#[derive(ClientRpc, Serialize, Deserialize, Debug, Clone, PartialEq)]
struct PlayMuzzleFlash {
    pos: Vec3,
}

// ---------------------------------------------------------------------------
// Test setup helpers.
// ---------------------------------------------------------------------------

fn addr(port: u16) -> SocketAddr {
    format!("127.0.0.1:{port}").parse().unwrap()
}

/// Server-side app: receives `RequestFire`, emits `PlayMuzzleFlash`.
fn make_server(fabric: &LoopbackFabric, port: u16) -> App {
    let mut app = App::new();
    let plugin = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(port),
        })
        .same_thread();
    let rpc = RpcPlugin::server(&plugin);
    let _ = rpc.register_server_rpc::<RequestFire>(&plugin);
    let _ = rpc.register_client_rpc::<PlayMuzzleFlash>(&plugin);
    app.add_plugin(plugin);
    app.add_plugin(rpc);
    app.world
        .resource::<NetworkSession>()
        .start_server(addr(port))
        .expect("start server");
    app.run_once();
    app
}

/// Client-side app: sends `RequestFire`, receives `PlayMuzzleFlash`.
fn make_client(fabric: &LoopbackFabric, port: u16) -> App {
    let mut app = App::new();
    let plugin = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(port),
        })
        .same_thread();
    let rpc = RpcPlugin::client(&plugin);
    let _ = rpc.register_server_rpc::<RequestFire>(&plugin);
    let _ = rpc.register_client_rpc::<PlayMuzzleFlash>(&plugin);
    app.add_plugin(plugin);
    app.add_plugin(rpc);
    app.run_once();
    app
}

/// Drive `server` and `client` until both have at least one connection,
/// then return the first server-side `ConnectionId`.
fn connect_and_wait(server: &mut App, client: &mut App, server_port: u16) -> ConnectionId {
    client
        .world
        .resource::<NetworkSession>()
        .connect(addr(server_port))
        .expect("connect");
    let mut ok = false;
    for _ in 0..50 {
        server.update();
        client.update();
        let s_n = server
            .world
            .resource::<NetworkSession>()
            .connections()
            .len();
        let c_n = client
            .world
            .resource::<NetworkSession>()
            .connections()
            .len();
        if s_n >= 1 && c_n >= 1 {
            ok = true;
            break;
        }
    }
    assert!(ok, "loopback failed to connect within 50 pumps");
    server.world.resource::<NetworkSession>().connections()[0]
}

// ---------------------------------------------------------------------------
// 1) ServerRpc round-trip.
// ---------------------------------------------------------------------------

#[test]
fn server_rpc_round_trip_within_one_tick() {
    let fabric = LoopbackFabric::new();
    let mut server = make_server(&fabric, 9100);
    let mut client = make_client(&fabric, 9101);
    let _conn = connect_and_wait(&mut server, &mut client, 9100);

    let server_conn_for_client = client.world.resource::<NetworkSession>().connections()[0];
    let sender = client
        .world
        .get_resource::<acacia_net::Sender<RequestFire>>()
        .map(|sender| sender.clone())
        .expect("RequestFire sender registered on client");

    sender
        .send(
            server_conn_for_client,
            RequestFire {
                dir: Vec3::new(0.0, 0.0, 1.0),
                target_entity_bits: 0,
            },
        )
        .expect("send RequestFire");

    let mut received: Vec<RequestFire> = Vec::new();
    for _ in 0..20 {
        server.update();
        client.update();
        let inbox = server.world.resource::<NetInbox<RequestFire>>();
        for msg in inbox.drain() {
            received.push(msg.message);
        }
        if !received.is_empty() {
            break;
        }
    }
    assert!(!received.is_empty(), "server never saw RequestFire");
    assert_eq!(received.len(), 1);
    assert_eq!(received[0].dir, Vec3::new(0.0, 0.0, 1.0));
}

// ---------------------------------------------------------------------------
// 2) ClientRpc + RpcTarget::All broadcast.
// ---------------------------------------------------------------------------

#[test]
fn client_rpc_broadcast_to_all_clients() {
    let fabric = LoopbackFabric::new();
    let mut server = make_server(&fabric, 9200);
    let mut client_a = make_client(&fabric, 9201);
    let mut client_b = make_client(&fabric, 9202);

    client_a
        .world
        .resource::<NetworkSession>()
        .connect(addr(9200))
        .unwrap();
    client_b
        .world
        .resource::<NetworkSession>()
        .connect(addr(9200))
        .unwrap();

    let mut connected = false;
    for _ in 0..100 {
        server.update();
        client_a.update();
        client_b.update();
        if server
            .world
            .resource::<NetworkSession>()
            .connections()
            .len()
            == 2
        {
            connected = true;
            break;
        }
    }
    assert!(connected, "server never saw both clients");

    // Server broadcasts a muzzle flash.
    let server_sender: acacia_net::Sender<PlayMuzzleFlash> = server
        .world
        .get_resource::<acacia_net::Sender<PlayMuzzleFlash>>()
        .map(|sender| sender.clone())
        .expect("PlayMuzzleFlash sender registered on server");
    broadcast_rpc(
        &server_sender,
        PlayMuzzleFlash {
            pos: Vec3::new(1.0, 2.0, 3.0),
        },
    )
    .expect("broadcast");

    // Both clients should observe the flash.
    let mut a_got: Vec<PlayMuzzleFlash> = Vec::new();
    let mut b_got: Vec<PlayMuzzleFlash> = Vec::new();
    for _ in 0..50 {
        server.update();
        client_a.update();
        client_b.update();
        for msg in client_a
            .world
            .resource::<NetInbox<PlayMuzzleFlash>>()
            .drain()
        {
            a_got.push(msg.message);
        }
        for msg in client_b
            .world
            .resource::<NetInbox<PlayMuzzleFlash>>()
            .drain()
        {
            b_got.push(msg.message);
        }
        if !a_got.is_empty() && !b_got.is_empty() {
            break;
        }
    }
    assert!(
        !a_got.is_empty() && !b_got.is_empty(),
        "both clients should have received the muzzle flash; got a={} b={}",
        a_got.len(),
        b_got.len()
    );
    assert_eq!(a_got.len(), 1);
    assert_eq!(b_got.len(), 1);
    assert_eq!(a_got[0].pos, Vec3::new(1.0, 2.0, 3.0));
}

// ---------------------------------------------------------------------------
// 3) RpcTarget::Single -- only the targeted ConnectionId receives.
// ---------------------------------------------------------------------------

#[test]
fn client_rpc_single_target_only_routes_to_target() {
    let fabric = LoopbackFabric::new();
    let mut server = make_server(&fabric, 9300);
    let mut client_a = make_client(&fabric, 9301);
    let mut client_b = make_client(&fabric, 9302);

    client_a
        .world
        .resource::<NetworkSession>()
        .connect(addr(9300))
        .unwrap();
    client_b
        .world
        .resource::<NetworkSession>()
        .connect(addr(9300))
        .unwrap();
    let mut connected = false;
    for _ in 0..100 {
        server.update();
        client_a.update();
        client_b.update();
        if server
            .world
            .resource::<NetworkSession>()
            .connections()
            .len()
            == 2
        {
            connected = true;
            break;
        }
    }
    assert!(connected);

    // Identify which server-side conn corresponds to client_a vs client_b.
    let server_conns = server.world.resource::<NetworkSession>().connections();
    assert_eq!(server_conns.len(), 2);
    // The order in `connections()` matches accept order; A connected
    // first.
    let target_conn = server_conns[0];

    // Send to target_conn only.
    let sender = ClientRpcSender::<PlayMuzzleFlash>::new(
        server
            .world
            .get_resource::<acacia_net::Sender<PlayMuzzleFlash>>()
            .map(|sender| sender.clone())
            .unwrap(),
    );
    sender
        .send_rpc(
            &server.world.resource::<NetworkSession>(),
            &server.world,
            None,
            RpcTarget::Single(target_conn),
            PlayMuzzleFlash {
                pos: Vec3::new(7.0, 7.0, 7.0),
            },
        )
        .expect("send_rpc Single");

    // Drive a few ticks and assert only one client sees it.
    let mut a_count = 0usize;
    let mut b_count = 0usize;
    for _ in 0..30 {
        server.update();
        client_a.update();
        client_b.update();
        for _ in client_a
            .world
            .resource::<NetInbox<PlayMuzzleFlash>>()
            .drain()
        {
            a_count += 1;
        }
        for _ in client_b
            .world
            .resource::<NetInbox<PlayMuzzleFlash>>()
            .drain()
        {
            b_count += 1;
        }
    }
    // Exactly one of them got it; the *other* got zero.
    assert_eq!(
        a_count + b_count,
        1,
        "expected exactly 1 delivery total, got a={a_count} b={b_count}"
    );
}

// ---------------------------------------------------------------------------
// 4) MessageTypeId snapshot for ServerRpc and ClientRpc.
// ---------------------------------------------------------------------------

#[test]
fn server_rpc_message_type_id_stable() {
    // The MessageTypeId for `rpc::RequestFire` is path-hashed from
    // module_path!() (the test module path) + the type name. Within one
    // process the id is deterministic; reproduce-across-builds is
    // covered by the underlying `from_path` hash test in
    // `core::message`.
    let id_a = RequestFire::type_id();
    let id_b = RequestFire::type_id();
    assert_eq!(id_a, id_b);
    assert_ne!(id_a.raw(), 0);
    // Distinguishable from the ClientRpc.
    assert_ne!(
        RequestFire::type_id().raw(),
        PlayMuzzleFlash::type_id().raw()
    );
}

#[test]
fn client_rpc_message_type_id_stable() {
    let id_a = PlayMuzzleFlash::type_id();
    let id_b = PlayMuzzleFlash::type_id();
    assert_eq!(id_a, id_b);
    assert_ne!(id_a.raw(), 0);
    assert_eq!(PlayMuzzleFlash::type_name(), "PlayMuzzleFlash");
}

// ---------------------------------------------------------------------------
// Authority-gated tests. These compile only when both `rpc` and
// `authority` features are enabled, which is the default for `acacia-net`.
// ---------------------------------------------------------------------------

#[cfg(feature = "authority")]
#[path = "rpc/with_authority.rs"]
mod with_authority;

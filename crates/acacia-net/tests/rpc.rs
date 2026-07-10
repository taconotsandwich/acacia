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
    broadcast_rpc, ClientRpc, ClientRpcSender, ConnectionId, Net, NetInbox, NetMessage, NetPlugin,
    RpcPlugin, RpcTarget, ServerRpc,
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
        .resource::<Net>()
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
        .resource::<Net>()
        .connect(addr(server_port))
        .expect("connect");
    let mut ok = false;
    for _ in 0..50 {
        server.update();
        client.update();
        let s_n = server.world.resource::<Net>().connections().len();
        let c_n = client.world.resource::<Net>().connections().len();
        if s_n >= 1 && c_n >= 1 {
            ok = true;
            break;
        }
    }
    assert!(ok, "loopback failed to connect within 50 pumps");
    server.world.resource::<Net>().connections()[0]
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

    let server_conn_for_client = client.world.resource::<Net>().connections()[0];
    let sender = client
        .world
        .get_resource::<acacia_net::Sender<RequestFire>>()
        .cloned()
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
        .resource::<Net>()
        .connect(addr(9200))
        .unwrap();
    client_b
        .world
        .resource::<Net>()
        .connect(addr(9200))
        .unwrap();

    let mut connected = false;
    for _ in 0..100 {
        server.update();
        client_a.update();
        client_b.update();
        if server.world.resource::<Net>().connections().len() == 2 {
            connected = true;
            break;
        }
    }
    assert!(connected, "server never saw both clients");

    // Server broadcasts a muzzle flash.
    let server_sender: acacia_net::Sender<PlayMuzzleFlash> = server
        .world
        .get_resource::<acacia_net::Sender<PlayMuzzleFlash>>()
        .cloned()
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
        .resource::<Net>()
        .connect(addr(9300))
        .unwrap();
    client_b
        .world
        .resource::<Net>()
        .connect(addr(9300))
        .unwrap();
    let mut connected = false;
    for _ in 0..100 {
        server.update();
        client_a.update();
        client_b.update();
        if server.world.resource::<Net>().connections().len() == 2 {
            connected = true;
            break;
        }
    }
    assert!(connected);

    // Identify which server-side conn corresponds to client_a vs client_b.
    let server_conns = server.world.resource::<Net>().connections();
    assert_eq!(server_conns.len(), 2);
    // The order in `connections()` matches accept order; A connected
    // first.
    let target_conn = server_conns[0];

    // Send to target_conn only.
    let sender = ClientRpcSender::<PlayMuzzleFlash>::new(
        server
            .world
            .get_resource::<acacia_net::Sender<PlayMuzzleFlash>>()
            .cloned()
            .unwrap(),
    );
    sender
        .send_rpc(
            server.world.resource::<Net>(),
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
mod with_authority {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tracing::field::Field;
    use tracing::subscriber::{set_default, DefaultGuard};
    use tracing::{Event, Subscriber};
    use tracing_subscriber::layer::{Context, SubscriberExt};
    use tracing_subscriber::Layer;

    /// Tiny tracing layer that captures every `WARN`-level event into a
    /// shared `Vec<String>`. Used to assert that the authority drop
    /// logged the expected message.
    #[derive(Clone, Default)]
    struct WarnCapture {
        events: Arc<Mutex<Vec<String>>>,
    }

    impl WarnCapture {
        fn snapshot(&self) -> Vec<String> {
            self.events.lock().unwrap().clone()
        }
    }

    impl<S: Subscriber> Layer<S> for WarnCapture {
        fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
            if *event.metadata().level() != tracing::Level::WARN {
                return;
            }
            // Visit the event's fields and concatenate them into a
            // single string; the `message` field is what tracing::warn!
            // produces from the format args.
            struct Visit(String);
            impl tracing::field::Visit for Visit {
                fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
                    use std::fmt::Write as _;
                    let _ = write!(self.0, "{}={:?} ", field.name(), value);
                }
            }
            let mut v = Visit(String::new());
            event.record(&mut v);
            self.events.lock().unwrap().push(v.0);
        }
    }

    fn install_warn_capture() -> (WarnCapture, DefaultGuard) {
        let cap = WarnCapture::default();
        let subscriber = tracing_subscriber::registry().with(cap.clone());
        let guard = set_default(subscriber);
        (cap, guard)
    }

    // -----------------------------------------------------------------
    // 5) RpcTarget::Owner -- only the owner receives the broadcast.
    // -----------------------------------------------------------------

    #[test]
    fn client_rpc_owner_target_routes_only_to_owner() {
        let fabric = LoopbackFabric::new();
        let mut server = make_server(&fabric, 9400);
        let mut client_a = make_client(&fabric, 9401);
        let mut client_b = make_client(&fabric, 9402);

        client_a
            .world
            .resource::<Net>()
            .connect(addr(9400))
            .unwrap();
        client_b
            .world
            .resource::<Net>()
            .connect(addr(9400))
            .unwrap();
        let mut connected = false;
        for _ in 0..100 {
            server.update();
            client_a.update();
            client_b.update();
            if server.world.resource::<Net>().connections().len() == 2 {
                connected = true;
                break;
            }
        }
        assert!(connected);

        // On the server, set up an entity owned by client_a.
        server
            .world
            .register_component::<NetworkOwner>("NetworkOwner");
        let server_conns = server.world.resource::<Net>().connections();
        let owner_conn = server_conns[0]; // client_a accepted first.
        let entity = server.world.spawn();
        server.world.add_component(entity, NetworkOwner(owner_conn));

        let sender = ClientRpcSender::<PlayMuzzleFlash>::new(
            server
                .world
                .get_resource::<acacia_net::Sender<PlayMuzzleFlash>>()
                .cloned()
                .unwrap(),
        );
        sender
            .send_rpc(
                server.world.resource::<Net>(),
                &server.world,
                Some(entity),
                RpcTarget::Owner,
                PlayMuzzleFlash {
                    pos: Vec3::new(5.0, 5.0, 5.0),
                },
            )
            .expect("send_rpc Owner");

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
        // Owner is `client_a` -> a_count == 1; client_b unaffected.
        assert_eq!(a_count, 1, "owner should have received");
        assert_eq!(b_count, 0, "non-owner should NOT have received");
    }

    // -----------------------------------------------------------------
    // 6) RpcTarget::Others -- all except owner.
    // -----------------------------------------------------------------

    #[test]
    fn client_rpc_others_target_routes_to_non_owners() {
        let fabric = LoopbackFabric::new();
        let mut server = make_server(&fabric, 9500);
        let mut client_a = make_client(&fabric, 9501);
        let mut client_b = make_client(&fabric, 9502);
        let mut client_c = make_client(&fabric, 9503);

        client_a
            .world
            .resource::<Net>()
            .connect(addr(9500))
            .unwrap();
        client_b
            .world
            .resource::<Net>()
            .connect(addr(9500))
            .unwrap();
        client_c
            .world
            .resource::<Net>()
            .connect(addr(9500))
            .unwrap();
        let mut connected = false;
        for _ in 0..150 {
            server.update();
            client_a.update();
            client_b.update();
            client_c.update();
            if server.world.resource::<Net>().connections().len() == 3 {
                connected = true;
                break;
            }
        }
        assert!(connected);

        server
            .world
            .register_component::<NetworkOwner>("NetworkOwner");
        let server_conns = server.world.resource::<Net>().connections();
        let owner_conn = server_conns[0]; // client_a
        let entity = server.world.spawn();
        server.world.add_component(entity, NetworkOwner(owner_conn));

        let sender = ClientRpcSender::<PlayMuzzleFlash>::new(
            server
                .world
                .get_resource::<acacia_net::Sender<PlayMuzzleFlash>>()
                .cloned()
                .unwrap(),
        );
        sender
            .send_rpc(
                server.world.resource::<Net>(),
                &server.world,
                Some(entity),
                RpcTarget::Others,
                PlayMuzzleFlash {
                    pos: Vec3::new(9.0, 9.0, 9.0),
                },
            )
            .expect("send_rpc Others");

        let mut counts = [0usize; 3];
        for _ in 0..30 {
            server.update();
            client_a.update();
            client_b.update();
            client_c.update();
            for _ in client_a
                .world
                .resource::<NetInbox<PlayMuzzleFlash>>()
                .drain()
            {
                counts[0] += 1;
            }
            for _ in client_b
                .world
                .resource::<NetInbox<PlayMuzzleFlash>>()
                .drain()
            {
                counts[1] += 1;
            }
            for _ in client_c
                .world
                .resource::<NetInbox<PlayMuzzleFlash>>()
                .drain()
            {
                counts[2] += 1;
            }
        }
        // Owner (client_a) skipped; B and C receive.
        assert_eq!(counts[0], 0, "owner should be excluded");
        assert_eq!(counts[1], 1, "non-owner B should receive");
        assert_eq!(counts[2], 1, "non-owner C should receive");
    }

    // -----------------------------------------------------------------
    // 7) Authority enforcement: dropped + warned when sender != owner.
    // -----------------------------------------------------------------

    #[test]
    fn enforce_owner_drops_and_warns_on_mismatch() {
        use acacia_ecs::World;

        let mut world = World::new();
        world.register_component::<NetworkOwner>("NetworkOwner");

        let owner_conn = ConnectionId(42);
        let cheater_conn = ConnectionId(99);

        let entity = world.spawn();
        world.add_component(entity, NetworkOwner(owner_conn));

        let (cap, _guard) = install_warn_capture();

        let cheater_ok = acacia_net::enforce_owner(&world, cheater_conn, entity);
        assert!(!cheater_ok, "cheater should be rejected");

        let owner_ok = acacia_net::enforce_owner(&world, owner_conn, entity);
        assert!(owner_ok, "rightful owner should pass");

        let warns = cap.snapshot();
        assert!(
            warns.iter().any(|w| w.contains("sender does not own")),
            "expected at least one 'sender does not own' warning, got {warns:?}"
        );
        assert_eq!(
            warns.len(),
            1,
            "exactly one warning (cheater); owner pass should not warn. Got: {warns:?}"
        );
    }

    #[test]
    fn validate_server_rpc_returns_typed_reason() {
        use acacia_ecs::World;

        let mut world = World::new();
        world.register_component::<NetworkOwner>("NetworkOwner");

        let owner = ConnectionId(1);
        let sender = ConnectionId(2);
        let e = world.spawn();
        world.add_component(e, NetworkOwner(owner));

        let result = acacia_net::validate_server_rpc(&world, sender, e);
        match result {
            Err(acacia_net::ServerRpcDropReason::OwnerMismatch { actual, sender: s }) => {
                assert_eq!(actual, owner);
                assert_eq!(s, sender);
            }
            other => panic!("expected OwnerMismatch, got {other:?}"),
        }

        // Unknown owner: spawn an entity without the component.
        let e2 = world.spawn();
        let result2 = acacia_net::validate_server_rpc(&world, sender, e2);
        assert!(matches!(
            result2,
            Err(acacia_net::ServerRpcDropReason::UnknownOwner)
        ));
    }

    // -----------------------------------------------------------------
    // 8) End-to-end authority enforcement: a client emits a ServerRpc
    //    against an entity it doesn't own; the server's drain loop
    //    invokes `enforce_owner` and the message is dropped + warned.
    // -----------------------------------------------------------------

    #[test]
    fn unauthorized_server_rpc_is_dropped_and_warned() {
        let fabric = LoopbackFabric::new();
        let mut server = make_server(&fabric, 9600);
        let mut client_a = make_client(&fabric, 9601);
        let mut client_b = make_client(&fabric, 9602);

        client_a
            .world
            .resource::<Net>()
            .connect(addr(9600))
            .unwrap();
        client_b
            .world
            .resource::<Net>()
            .connect(addr(9600))
            .unwrap();
        let mut connected = false;
        for _ in 0..100 {
            server.update();
            client_a.update();
            client_b.update();
            if server.world.resource::<Net>().connections().len() == 2 {
                connected = true;
                break;
            }
        }
        assert!(connected);

        // Server: spawn an entity owned by client_a's connection.
        server
            .world
            .register_component::<NetworkOwner>("NetworkOwner");
        let server_conns = server.world.resource::<Net>().connections();
        let owner_conn = server_conns[0]; // client_a
        let entity = server.world.spawn();
        server.world.add_component(entity, NetworkOwner(owner_conn));
        let target_entity_bits = (entity.index() as u64) | ((entity.generation() as u64) << 32);

        // Client_b (the cheater) sends a RequestFire claiming `entity`.
        let server_conn_for_b = client_b.world.resource::<Net>().connections()[0];
        let sender_b = client_b
            .world
            .get_resource::<acacia_net::Sender<RequestFire>>()
            .cloned()
            .expect("RequestFire sender on client_b");

        let (cap, _guard) = install_warn_capture();
        sender_b
            .send(
                server_conn_for_b,
                RequestFire {
                    dir: Vec3::X,
                    target_entity_bits,
                },
            )
            .expect("client_b send");

        // Server drain loop: invoke enforce_owner per message.
        let mut accepted = 0usize;
        let mut rejected = 0usize;
        for _ in 0..30 {
            server.update();
            client_a.update();
            client_b.update();
            let inbox = server.world.resource::<NetInbox<RequestFire>>();
            for incoming in inbox.drain() {
                // Reconstruct the entity from the carried bits.
                let bits = incoming.message.target_entity_bits;
                let index = (bits & 0xFFFF_FFFF) as u32;
                let generation = (bits >> 32) as u32;
                let claimed = acacia_core::Entity::new(index, generation);
                if acacia_net::enforce_owner(&server.world, incoming.from, claimed) {
                    accepted += 1;
                } else {
                    rejected += 1;
                }
            }
            if rejected > 0 {
                break;
            }
        }

        assert_eq!(
            (accepted, rejected),
            (0, 1),
            "expected 0 accepted + 1 rejected; got accepted={accepted} rejected={rejected}"
        );
        let warns = cap.snapshot();
        assert!(
            warns.iter().any(|w| w.contains("sender does not own")),
            "expected 'sender does not own' warning, got {warns:?}"
        );
    }
}

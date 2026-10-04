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
        .resource::<NetworkSession>()
        .connect(addr(9400))
        .unwrap();
    client_b
        .world
        .resource::<NetworkSession>()
        .connect(addr(9400))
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

    // On the server, set up an entity owned by client_a.
    server
        .world
        .register_component::<NetworkOwner>("NetworkOwner");
    let server_conns = server.world.resource::<NetworkSession>().connections();
    let owner_conn = server_conns[0]; // client_a accepted first.
    let entity = server.world.spawn();
    server.world.add_component(entity, NetworkOwner(owner_conn));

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
        .resource::<NetworkSession>()
        .connect(addr(9500))
        .unwrap();
    client_b
        .world
        .resource::<NetworkSession>()
        .connect(addr(9500))
        .unwrap();
    client_c
        .world
        .resource::<NetworkSession>()
        .connect(addr(9500))
        .unwrap();
    let mut connected = false;
    for _ in 0..150 {
        server.update();
        client_a.update();
        client_b.update();
        client_c.update();
        if server
            .world
            .resource::<NetworkSession>()
            .connections()
            .len()
            == 3
        {
            connected = true;
            break;
        }
    }
    assert!(connected);

    server
        .world
        .register_component::<NetworkOwner>("NetworkOwner");
    let server_conns = server.world.resource::<NetworkSession>().connections();
    let owner_conn = server_conns[0]; // client_a
    let entity = server.world.spawn();
    server.world.add_component(entity, NetworkOwner(owner_conn));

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
        .resource::<NetworkSession>()
        .connect(addr(9600))
        .unwrap();
    client_b
        .world
        .resource::<NetworkSession>()
        .connect(addr(9600))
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

    // Server: spawn an entity owned by client_a's connection.
    server
        .world
        .register_component::<NetworkOwner>("NetworkOwner");
    let server_conns = server.world.resource::<NetworkSession>().connections();
    let owner_conn = server_conns[0]; // client_a
    let entity = server.world.spawn();
    server.world.add_component(entity, NetworkOwner(owner_conn));
    let target_entity_bits = (entity.index() as u64) | ((entity.generation() as u64) << 32);

    // Client_b (the cheater) sends a RequestFire claiming `entity`.
    let server_conn_for_b = client_b.world.resource::<NetworkSession>().connections()[0];
    let sender_b = client_b
        .world
        .get_resource::<acacia_net::Sender<RequestFire>>()
        .map(|sender| sender.clone())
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

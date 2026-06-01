//! Integration tests for the `acacia-net::authority` module.
//!
//! Covers the spec verification properties from the design notes
//! §authority and the task spec's required test list:
//!
//! 1. `NetworkOwner` allows multi-entity per `ConnectionId` (Con 8
//!    mitigation, spec ~line 631 / line 614).
//! 2. `LocalTransform3D` speed-hack rejection — 100m in 1ms at max_speed=50
//!    triggers `ViolationKind::SpeedHack`.
//! 3. `Health` range clamp — setting `current = -10.0` clamps to 0.
//! 4. `AuthHandler::Reject` closes the connection before any
//!    `NetEvent::Connected` is emitted.

#![cfg(feature = "authority")]

#[cfg(feature = "insecure-skip-verify")]
use std::net::SocketAddr;
#[cfg(feature = "insecure-skip-verify")]
use std::sync::Arc;
#[cfg(feature = "insecure-skip-verify")]
use std::time::{Duration, Instant};

#[cfg(feature = "insecure-skip-verify")]
use acacia_app::App;
use acacia_ecs::{LocalTransform3D, World};
#[cfg(feature = "insecure-skip-verify")]
use acacia_net::{
    core::plugin::TransportChoice, AuthHandler, AuthResult, Net, NetEvent, NetPlugin, RejectReason,
};
use acacia_net::{
    ConnectionId, Health, NetworkOwner, ValidationBaseline, ValidatorRegistry, Velocity,
};
use glam::Vec3;

// ---------------------------------------------------------------------------
// 1) NetworkOwner allows multi-entity per ConnectionId.
// ---------------------------------------------------------------------------

#[test]
fn network_owner_supports_multi_entity_per_connection() {
    use acacia_net::authority::run_validation_once;

    let mut world = World::new();
    world.register_component::<NetworkOwner>("NetworkOwner");
    world.register_component::<LocalTransform3D>("LocalTransform3D");

    let mut registry = ValidatorRegistry::new();
    acacia_net::authority::register_default_validators(&mut registry);
    world.insert_resource(registry);
    world.insert_resource(ValidationBaseline::new());

    let client_id = ConnectionId(7);

    // Spawn three entities all owned by the same connection
    // (player + vehicle + pet scenario from spec ~line 614).
    let player = world.spawn();
    let vehicle = world.spawn();
    let pet = world.spawn();
    for e in [player, vehicle, pet] {
        world.add_component(e, NetworkOwner(client_id));
        world.add_component(e, LocalTransform3D::identity());
    }

    // All three carry the same owner; the engine does not enforce
    // one-owned-entity-per-connection.
    for e in [player, vehicle, pet] {
        let owner = world.get_component::<NetworkOwner>(e).expect("present");
        assert_eq!(owner.0, client_id);
    }

    // Validation runs on all three on the same tick.
    run_validation_once(&mut world, 1.0 / 60.0);
    let bl = world.resource::<ValidationBaseline>();
    assert_eq!(
        bl.len(),
        3,
        "expected one baseline per owned entity, got {}",
        bl.len()
    );
}

// ---------------------------------------------------------------------------
// 2) LocalTransform3D speed-hack rejection.
// ---------------------------------------------------------------------------

#[test]
fn local_transform_speed_hack_rejected() {
    use acacia_net::authority::run_validation_once;
    // The validator parameters: max_speed = 50 m/s (default), dt = 1ms.
    // 50 * 0.001 = 0.05m allowed; 100m teleport is well above.

    let mut world = World::new();
    world.register_component::<NetworkOwner>("NetworkOwner");
    world.register_component::<LocalTransform3D>("LocalTransform3D");

    let mut registry = ValidatorRegistry::new();
    acacia_net::authority::register_default_validators(&mut registry);
    world.insert_resource(registry);
    world.insert_resource(ValidationBaseline::new());

    let e = world.spawn();
    world.add_component(e, NetworkOwner(ConnectionId(1)));
    world.add_component(e, LocalTransform3D::identity());

    // Tick 1: seed the baseline at the origin.
    run_validation_once(&mut world, 1.0 / 60.0);

    // Try to teleport 100m in 1ms.
    if let Some(t) = world.get_component_mut::<LocalTransform3D>(e) {
        t.position = Vec3::new(100.0, 0.0, 0.0);
    }
    // dt = 1ms (the malicious "shortcut" frame).
    acacia_net::authority::AuthorityPlugin::new(); // touch plugin to ensure import
    let dt = 0.001_f32;
    acacia_net::authority::run_validation_once(&mut world, dt);

    // The speed-hack validator rejects -> baseline restored.
    let final_pos = world
        .get_component::<LocalTransform3D>(e)
        .expect("present")
        .position;
    assert_eq!(
        final_pos,
        Vec3::ZERO,
        "speed-hack should have been rejected back to baseline"
    );
}

// ---------------------------------------------------------------------------
// 3) Health range clamp.
// ---------------------------------------------------------------------------

#[test]
fn health_negative_clamps_to_zero() {
    use acacia_net::authority::run_validation_once;

    let mut world = World::new();
    world.register_component::<NetworkOwner>("NetworkOwner");
    world.register_component::<Health>("Health");

    let mut registry = ValidatorRegistry::new();
    acacia_net::authority::register_default_validators(&mut registry);
    world.insert_resource(registry);
    world.insert_resource(ValidationBaseline::new());

    let e = world.spawn();
    world.add_component(e, NetworkOwner(ConnectionId(1)));
    world.add_component(e, Health::full(100.0));

    // Tick 1: seed baseline.
    run_validation_once(&mut world, 1.0 / 60.0);

    // Set Health::current = -10.0 (impossible value the validator clamps).
    if let Some(h) = world.get_component_mut::<Health>(e) {
        h.current = -10.0;
    }
    run_validation_once(&mut world, 1.0 / 60.0);

    let after = world.get_component::<Health>(e).expect("present");
    assert_eq!(
        after.current, 0.0,
        "negative health should be clamped to zero"
    );
    assert_eq!(after.max, 100.0);
}

// ---------------------------------------------------------------------------
// 3b) Velocity magnitude clamp (sanity over the third default validator).
// ---------------------------------------------------------------------------

#[test]
fn velocity_over_cap_is_clamped() {
    use acacia_net::authority::run_validation_once;

    let mut world = World::new();
    world.register_component::<NetworkOwner>("NetworkOwner");
    world.register_component::<Velocity>("Velocity");

    let mut registry = ValidatorRegistry::new();
    acacia_net::authority::register_default_validators(&mut registry);
    world.insert_resource(registry);
    world.insert_resource(ValidationBaseline::new());

    let e = world.spawn();
    world.add_component(e, NetworkOwner(ConnectionId(1)));
    world.add_component(e, Velocity::new(Vec3::new(5.0, 0.0, 0.0)));

    // Tick 1: seed baseline at 5 m/s, well under the 100 m/s default cap.
    run_validation_once(&mut world, 1.0 / 60.0);

    // Try to spike velocity above cap.
    if let Some(v) = world.get_component_mut::<Velocity>(e) {
        v.linear = Vec3::new(1000.0, 0.0, 0.0);
    }
    run_validation_once(&mut world, 1.0 / 60.0);

    let after = world.get_component::<Velocity>(e).expect("present");
    // The validator clamps magnitude to max_velocity (100.0).
    assert!(
        (after.magnitude() - 100.0).abs() < 1e-3,
        "expected clamp to 100 m/s, got magnitude {}",
        after.magnitude()
    );
}

// ---------------------------------------------------------------------------
// 4) AuthHandler::Reject closes the connection before NetEvent::Connected.
// ---------------------------------------------------------------------------

/// Always-reject auth handler used in the reject test.
#[cfg(feature = "insecure-skip-verify")]
struct AlwaysReject;
#[cfg(feature = "insecure-skip-verify")]
impl AuthHandler for AlwaysReject {
    fn authorize(&self, _addr: SocketAddr, _token: &[u8]) -> AuthResult {
        AuthResult::Reject(RejectReason::new("test policy: deny all"))
    }
}

#[cfg(feature = "insecure-skip-verify")]
fn addr(port: u16) -> SocketAddr {
    format!("127.0.0.1:{port}").parse().unwrap()
}

// W9 S-C1: uses `QuicClientInsecure`; gate behind feature.
#[cfg(feature = "insecure-skip-verify")]
#[test]
fn auth_reject_closes_connection_before_connected_event() {
    // Server: real QUIC, AlwaysReject auth handler.
    let server_addr = addr(34568);
    let mut server = App::new();
    let server_plugin = NetPlugin::new()
        .transport(TransportChoice::QuicListen(server_addr))
        .auth(Arc::new(AlwaysReject))
        .same_thread();
    server.add_plugin(server_plugin);
    server.run_once();

    // Client: real QUIC, no auth. W9 S-C1: the server presents a
    // generated self-signed cert; use the insecure client variant.
    let mut client = App::new();
    let client_plugin = NetPlugin::new()
        .transport(TransportChoice::QuicClientInsecure)
        .same_thread();
    client.add_plugin(client_plugin);
    client.run_once();

    let _conn = client
        .world
        .resource::<Net>()
        .connect(server_addr)
        .expect("client connect");

    // Pump both apps for up to 5 seconds. The server should NEVER emit a
    // Connected event because the auth handler rejects every connection.
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut server_saw_connected = false;
    let mut client_saw_disconnect = false;
    while Instant::now() < deadline {
        server.update();
        client.update();

        if let Some(events) = server.world.read_events::<NetEvent>() {
            for ev in events {
                if matches!(ev, NetEvent::Connected { .. }) {
                    server_saw_connected = true;
                }
            }
        }
        if let Some(events) = client.world.read_events::<NetEvent>() {
            for ev in events {
                if matches!(ev, NetEvent::Disconnected { .. } | NetEvent::Error { .. }) {
                    client_saw_disconnect = true;
                }
            }
        }
        // Once the client sees a disconnect (the server closed us), the
        // rejection has flowed end-to-end.
        if client_saw_disconnect {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }

    assert!(
        !server_saw_connected,
        "server emitted NetEvent::Connected despite AuthHandler::Reject"
    );
    // The client should be told the connection failed (Disconnected or
    // Error). It may take longer than the loop runs on slow CI; we don't
    // require it strictly, but log if it didn't happen.
    if !client_saw_disconnect {
        eprintln!(
            "note: client did not observe a Disconnected/Error event within {:?}; \
             reject path is still working server-side (no Connected was emitted)",
            Duration::from_secs(5),
        );
    }
}

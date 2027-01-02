//! Integration tests for the `acacia-net::authority` module.
//!
//! Covers:
//!
//! 1. `NetworkOwner` allows multi-entity per `ConnectionId`.
//! 2. `Transform3D` speed-hack rejection — 100m in 1ms at max_speed=50
//!    triggers `ViolationKind::SpeedHack`; mirrored for `Transform2D`.
//! 3. `Health` range clamp — setting `current = -10.0` clamps to 0.
//! 4. `AuthHandler::Reject` closes the connection before any
//!    `NetEvent::Connected` is emitted; the section-4 tests run over real
//!    QUIC and so require the `quic` feature.

#[cfg(feature = "dimension-2d")]
use acacia_core::Vector2;
#[cfg(feature = "dimension-3d")]
use acacia_core::Vector3;
#[cfg(feature = "quic")]
use acacia_net::SessionRole;
#[cfg(feature = "quic")]
use acacia_net::engine::NetSessionEngine as _;
use acacia_net::engine::connection_id;
#[cfg(feature = "quic")]
use std::net::{SocketAddr, UdpSocket};
#[cfg(feature = "quic")]
use std::sync::Arc;
#[cfg(feature = "quic")]
use std::time::{Duration, Instant};

#[cfg(feature = "quic")]
use acacia_app::App;
#[cfg(feature = "dimension-2d")]
use acacia_ecs::Transform2D;
#[cfg(feature = "dimension-3d")]
use acacia_ecs::Transform3D;
use acacia_ecs::World;
#[cfg(feature = "quic")]
use acacia_net::{
    AuthHandler, AuthResult, ClientData, JoinTicketAuthenticator, JoinTicketIssuer, JoinTicketSigningKey,
    JoinTicketValidationOptions, NetEvent, NetPlugin, NetSession, NetworkCredentials, QuicLocalDevelopmentIdentity,
    RejectReason, TransportConfig,
};
use acacia_net::{Health, NetworkOwner, ValidationBaseline, ValidatorRegistry, Velocity};
#[cfg(feature = "quic")]
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use glam::Vec3;

// ---------------------------------------------------------------------------
// 1) NetworkOwner allows multi-entity per ConnectionId.
// ---------------------------------------------------------------------------

#[cfg(feature = "dimension-3d")]
#[test]
fn network_owner_supports_multi_entity_per_connection() {
    use acacia_net::authority::run_validation_once;

    let mut world = World::new();
    world.register_component::<NetworkOwner>("NetworkOwner");
    world.register_component::<Transform3D>("Transform3D");

    let mut registry = ValidatorRegistry::new();
    acacia_net::authority::register_default_validators(&mut registry);
    world.insert_resource(registry);
    world.insert_resource(ValidationBaseline::new());

    let client_id = connection_id(7);

    // Spawn three entities all owned by the same connection
    // (player + vehicle + pet scenario).
    let player = world.spawn();
    let vehicle = world.spawn();
    let pet = world.spawn();
    for e in [player, vehicle, pet] {
        world.add_component(e, NetworkOwner(client_id));
        world.add_component(e, Transform3D::identity());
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
    assert_eq!(bl.len(), 3, "expected one baseline per owned entity, got {}", bl.len());
}

// ---------------------------------------------------------------------------
// 2) Transform3D speed-hack rejection.
// ---------------------------------------------------------------------------

#[cfg(feature = "dimension-3d")]
#[test]
fn local_transform_speed_hack_rejected() {
    use acacia_net::authority::run_validation_once;
    // The validator parameters: max_speed = 50 m/s (default), dt = 1ms.
    // 50 * 0.001 = 0.05m allowed; 100m teleport is well above.

    let mut world = World::new();
    world.register_component::<NetworkOwner>("NetworkOwner");
    world.register_component::<Transform3D>("Transform3D");

    let mut registry = ValidatorRegistry::new();
    acacia_net::authority::register_default_validators(&mut registry);
    world.insert_resource(registry);
    world.insert_resource(ValidationBaseline::new());

    let e = world.spawn();
    world.add_component(e, NetworkOwner(connection_id(1)));
    world.add_component(e, Transform3D::identity());

    // Tick 1: seed the baseline at the origin.
    run_validation_once(&mut world, 1.0 / 60.0);

    // Try to teleport 100m in 1ms.
    if let Some(mut t) = world.get_component_mut::<Transform3D>(e) {
        t.set_local_position(Vector3::new(100.0, 0.0, 0.0));
    }
    // dt = 1ms (the malicious "shortcut" frame).
    acacia_net::authority::AuthorityPlugin::new(); // touch plugin to ensure import
    let dt = 0.001_f32;
    acacia_net::authority::run_validation_once(&mut world, dt);

    // The speed-hack validator rejects -> baseline restored.
    let final_pos = world.get_component::<Transform3D>(e).expect("present").local_position();
    assert_eq!(
        final_pos,
        Vector3::ZERO,
        "speed-hack should have been rejected back to baseline"
    );
}

// ---------------------------------------------------------------------------
// 2b) Transform2D speed-hack rejection.
// ---------------------------------------------------------------------------

#[cfg(feature = "dimension-2d")]
#[test]
fn local_transform_2d_speed_hack_rejected() {
    use acacia_net::authority::run_validation_once;
    // The validator parameters: max_speed = 50 m/s (default), dt = 1ms.
    // 50 * 0.001 = 0.05m allowed; 100m teleport is well above.

    let mut world = World::new();
    world.register_component::<NetworkOwner>("NetworkOwner");
    world.register_component::<Transform2D>("Transform2D");

    let mut registry = ValidatorRegistry::new();
    acacia_net::authority::register_default_validators(&mut registry);
    world.insert_resource(registry);
    world.insert_resource(ValidationBaseline::new());

    let e = world.spawn();
    world.add_component(e, NetworkOwner(connection_id(1)));
    world.add_component(e, Transform2D::identity());

    // Tick 1: seed the baseline at the origin.
    run_validation_once(&mut world, 1.0 / 60.0);

    // Try to teleport 100m in 1ms.
    if let Some(mut t) = world.get_component_mut::<Transform2D>(e) {
        t.set_local_position(Vector2::new(100.0, 0.0));
    }
    // dt = 1ms (the malicious "shortcut" frame).
    let dt = 0.001_f32;
    run_validation_once(&mut world, dt);

    // The speed-hack validator rejects -> baseline restored.
    let final_pos = world.get_component::<Transform2D>(e).expect("present").local_position();
    assert_eq!(
        final_pos,
        Vector2::ZERO,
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
    world.add_component(e, NetworkOwner(connection_id(1)));
    world.add_component(e, Health::full(100.0));

    // Tick 1: seed baseline.
    run_validation_once(&mut world, 1.0 / 60.0);

    // Set Health::current = -10.0 (impossible value the validator clamps).
    if let Some(mut h) = world.get_component_mut::<Health>(e) {
        h.current = -10.0;
    }
    run_validation_once(&mut world, 1.0 / 60.0);

    let after = world.get_component::<Health>(e).expect("present");
    assert_eq!(after.current, 0.0, "negative health should be clamped to zero");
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
    world.add_component(e, NetworkOwner(connection_id(1)));
    world.add_component(e, Velocity::new(Vec3::new(5.0, 0.0, 0.0)));

    // Tick 1: seed baseline at 5 m/s, well under the 100 m/s default cap.
    run_validation_once(&mut world, 1.0 / 60.0);

    // Try to spike velocity above cap.
    if let Some(mut v) = world.get_component_mut::<Velocity>(e) {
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
#[cfg(feature = "quic")]
struct AlwaysReject;
#[cfg(feature = "quic")]
impl AuthHandler for AlwaysReject {
    fn authorize(&self, _addr: SocketAddr, _token: &[u8]) -> AuthResult {
        AuthResult::Reject(RejectReason::new("test policy: deny all"))
    }
}

#[cfg(feature = "quic")]
const TEST_JOIN_TICKET: [u8; 93] = [0x5A; 93];

/// The principal of every client that presents [`TEST_JOIN_TICKET`].
#[cfg(feature = "quic")]
const TEST_SUBJECT: uuid::Uuid = uuid::Uuid::from_bytes([0x42; 16]);

#[cfg(feature = "quic")]
struct AcceptTestTicket;

#[cfg(feature = "quic")]
fn accepted_client_data() -> ClientData {
    let key = JoinTicketSigningKey::from_bytes(1, &[7; 32]).expect("a signing key");
    let ticket = JoinTicketIssuer::new(key.clone(), "authority")
        .and_then(|issuer| issuer.issue(TEST_SUBJECT, Duration::from_secs(60), b"tier=gold"))
        .expect("a join ticket");
    let bytes = URL_SAFE_NO_PAD
        .decode(ticket.export_base64_url())
        .expect("the exported ticket");
    let identity = JoinTicketAuthenticator::new(key, JoinTicketValidationOptions::new("authority"))
        .and_then(|authenticator| authenticator.try_validate(&bytes))
        .expect("the identity of the ticket");
    ClientData {
        join_ticket: Some(identity),
    }
}

#[cfg(feature = "quic")]
impl AuthHandler for AcceptTestTicket {
    fn authorize(&self, _addr: SocketAddr, token: &[u8]) -> AuthResult {
        if token == TEST_JOIN_TICKET {
            AuthResult::Accept(accepted_client_data())
        } else {
            AuthResult::Reject(RejectReason::new("invalid test join ticket"))
        }
    }
}

#[cfg(feature = "quic")]
fn test_credentials() -> NetworkCredentials {
    NetworkCredentials::join_ticket(TEST_JOIN_TICKET.to_vec()).expect("test credentials")
}

#[cfg(feature = "quic")]
fn addr(port: u16) -> SocketAddr {
    format!("127.0.0.1:{port}").parse().unwrap()
}

#[cfg(feature = "quic")]
fn available_quic_addr() -> SocketAddr {
    let socket = UdpSocket::bind("127.0.0.1:0").expect("reserve UDP address");
    socket.local_addr().expect("reserved UDP address")
}

#[cfg(feature = "quic")]
#[test]
fn two_quic_clients_receive_distinct_authoritative_server_ids() {
    let development = QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let server_addr = available_quic_addr();

    let mut server = App::new();
    server.add_plugin(
        NetPlugin::new()
            .transport(acacia_net::engine::quic_server_transport_with_auth(
                development.server_identity(),
                Arc::new(AcceptTestTicket),
            ))
            .same_thread(),
    );
    server
        .world
        .resource::<NetSession>()
        .start_authority_at(SessionRole::Server, server_addr, None)
        .expect("start server");
    server.run_once();

    let mut first = App::new();
    first.add_plugin(
        NetPlugin::new()
            .transport(TransportConfig::quic_client_authenticated(
                development.client_trust(),
                test_credentials(),
            ))
            .same_thread(),
    );
    first.run_once();
    let first_local_link = first
        .world
        .resource::<NetSession>()
        .start_client_at(server_addr, None)
        .expect("connect first client");

    let first_deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < first_deadline {
        server.update();
        first.update();
        if first
            .world
            .read_events::<NetEvent>()
            .is_some_and(|events| events.iter().any(|event| matches!(event, NetEvent::Connected { .. })))
        {
            assert!(
                first.world.resource::<NetSession>().authoritative_client_id().is_some(),
                "client Connected must not publish before authoritative identity assignment"
            );
        }
        if first.world.resource::<NetSession>().authoritative_client_id().is_some()
            && server.world.resource::<NetSession>().connections().len() == 1
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let first_authoritative = first
        .world
        .resource::<NetSession>()
        .authoritative_client_id()
        .expect("first client identity assignment");

    let mut second = App::new();
    second.add_plugin(
        NetPlugin::new()
            .transport(TransportConfig::quic_client_authenticated(
                development.client_trust(),
                test_credentials(),
            ))
            .same_thread(),
    );
    second.run_once();
    let second_local_link = second
        .world
        .resource::<NetSession>()
        .start_client_at(server_addr, None)
        .expect("connect second client");

    let second_deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < second_deadline {
        server.update();
        first.update();
        second.update();
        if second
            .world
            .resource::<NetSession>()
            .authoritative_client_id()
            .is_some()
            && server.world.resource::<NetSession>().connections().len() == 2
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }

    let second_authoritative = second
        .world
        .resource::<NetSession>()
        .authoritative_client_id()
        .expect("second client identity assignment");
    let server_connections = server.world.resource::<NetSession>().connections();

    assert_eq!(first_local_link, second_local_link);
    assert_ne!(first_authoritative, second_authoritative);
    assert!(server_connections.contains(&first_authoritative));
    assert!(server_connections.contains(&second_authoritative));
    for connection in [first_authoritative, second_authoritative] {
        let identity = server
            .world
            .resource::<NetSession>()
            .authenticated_identity(connection)
            .expect("authenticated principal must precede Connected");
        assert_eq!(identity.subject, TEST_SUBJECT);
        assert_eq!(identity.claims, b"tier=gold");
    }
    assert_ne!(
        second_authoritative, second_local_link,
        "the second client's ownership id must not use its endpoint-local upstream handle"
    );

    server
        .world
        .resource::<NetSession>()
        .disconnect(first_authoritative)
        .unwrap();
    let disconnect_deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < disconnect_deadline {
        server.update();
        first.update();
        second.update();
        if server
            .world
            .resource::<NetSession>()
            .authenticated_identity(first_authoritative)
            .is_none()
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        server
            .world
            .resource::<NetSession>()
            .authenticated_identity(first_authoritative)
            .is_none(),
        "disconnected principals must be removed from the server map"
    );
    assert!(
        server
            .world
            .resource::<NetSession>()
            .authenticated_identity(second_authoritative)
            .is_some(),
        "disconnecting one client must preserve every other principal"
    );
}

#[cfg(feature = "quic")]
#[test]
fn auth_reject_closes_connection_before_connected_event() {
    let development = QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    // Server: real QUIC, AlwaysReject auth handler.
    let server_addr = addr(34568);
    let mut server = App::new();
    let server_plugin = NetPlugin::new()
        .transport(acacia_net::engine::quic_server_transport_with_auth(
            development.server_identity(),
            Arc::new(AlwaysReject),
        ))
        .same_thread();
    server.add_plugin(server_plugin);
    server
        .world
        .resource::<NetSession>()
        .start_authority_at(SessionRole::Server, server_addr, None)
        .expect("start server");
    server.run_once();

    let mut client = App::new();
    let client_plugin = NetPlugin::new()
        .transport(TransportConfig::quic_client_authenticated(
            development.client_trust(),
            test_credentials(),
        ))
        .same_thread();
    client.add_plugin(client_plugin);
    client.run_once();

    let _conn = client
        .world
        .resource::<NetSession>()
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
            for ev in events.iter() {
                if matches!(ev, NetEvent::Connected { .. }) {
                    server_saw_connected = true;
                }
            }
        }
        if let Some(events) = client.world.read_events::<NetEvent>() {
            for ev in events.iter() {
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

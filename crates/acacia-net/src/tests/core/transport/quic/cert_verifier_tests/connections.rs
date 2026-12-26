use super::*;

#[test]
fn endpoint_factory_binds_ipv4_clients_for_ipv4_peers_across_restarts() {
    let development = QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let server = local_server(&development.server_identity());
    let server_addr = server.local_addr().expect("server local address");
    let mut factory = EndpointFactory::new(
        Some(TransportChoice::Quic(QuicEndpointConfig::client_authenticated(
            development.client_trust(),
            test_credentials(),
        ))),
        None,
    );

    let first = open_factory_client(&mut factory, server_addr);
    assert!(first.local_addr().expect("client local address").is_ipv4());
    drop(first);

    let restarted = open_factory_client(&mut factory, server_addr);
    assert!(
        restarted
            .local_addr()
            .expect("restarted client local address")
            .is_ipv4()
    );
    assert!(run_handshake(server, restarted));
}

#[test]
fn endpoint_factory_binds_ipv6_clients_for_ipv6_peers_when_available() {
    let Ok(probe) = std::net::UdpSocket::bind("[::1]:0") else {
        return;
    };
    drop(probe);

    let development = QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let server = QuicTransport::listen_with_identity_and_auth(
        "[::1]:0".parse().expect("IPv6 loopback address"),
        &development.server_identity(),
        test_authenticator(),
    )
    .expect("listen on IPv6 loopback");
    let server_addr = server.local_addr().expect("server local address");
    let mut factory = EndpointFactory::new(
        Some(TransportChoice::Quic(QuicEndpointConfig::client_authenticated(
            development.client_trust(),
            test_credentials(),
        ))),
        None,
    );

    let client = open_factory_client(&mut factory, server_addr);
    assert!(client.local_addr().expect("client local address").is_ipv6());
    assert!(run_handshake(server, client));
}

#[test]
fn disconnect_signal_closes_a_real_connection() {
    let development = QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let mut server = local_server(&development.server_identity());
    let addr = server.local_addr().expect("server local address");
    let mut client = local_client(&development.client_trust());
    let client_conn = client.connect(addr).expect("connect issue");

    let connect_deadline = Instant::now() + Duration::from_secs(5);
    let mut client_connected = false;
    let mut server_connected = false;
    while Instant::now() < connect_deadline && !(client_connected && server_connected) {
        client_connected |= poll_events(&mut client)
            .iter()
            .any(|event| matches!(event, TransportEvent::Connected { .. }));
        server_connected |= poll_events(&mut server)
            .iter()
            .any(|event| matches!(event, TransportEvent::Connected { .. }));
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(client_connected && server_connected);

    client.disconnect(client_conn);
    let disconnect_deadline = Instant::now() + Duration::from_secs(5);
    let mut client_closed_locally = false;
    let mut server_disconnected = false;
    while Instant::now() < disconnect_deadline && !(client_closed_locally && server_disconnected) {
        client_closed_locally |= poll_events(&mut client).iter().any(|event| {
            matches!(
                event,
                TransportEvent::Disconnected {
                    reason: DisconnectReason::LocalClose,
                    ..
                }
            )
        });
        server_disconnected |= poll_events(&mut server)
            .iter()
            .any(|event| matches!(event, TransportEvent::Disconnected { .. }));
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(client_closed_locally, "client did not report local close");
    assert!(server_disconnected, "server did not observe remote close");
}

#[test]
fn disconnect_then_immediate_transport_drop_reaches_the_remote_peer() {
    let development = QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let mut server = local_server(&development.server_identity());
    let addr = server.local_addr().expect("server local address");
    let mut client = local_client(&development.client_trust());
    let client_conn = client.connect(addr).expect("connect issue");

    let connect_deadline = Instant::now() + Duration::from_secs(5);
    let mut client_connected = false;
    let mut server_connected = false;
    while Instant::now() < connect_deadline && !(client_connected && server_connected) {
        client_connected |= poll_events(&mut client)
            .iter()
            .any(|event| matches!(event, TransportEvent::Connected { .. }));
        server_connected |= poll_events(&mut server)
            .iter()
            .any(|event| matches!(event, TransportEvent::Connected { .. }));
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(client_connected && server_connected);

    // Runtime/session stop performs this exact sequence. Disconnect must
    // remain nonblocking, while transport teardown supplies the bounded
    // grace window in which the driver and endpoint flush the close frame.
    client.disconnect(client_conn);
    drop(client);

    let disconnect_deadline = Instant::now() + Duration::from_secs(5);
    let mut server_observed_remote_close = false;
    while Instant::now() < disconnect_deadline && !server_observed_remote_close {
        server_observed_remote_close |= poll_events(&mut server).iter().any(|event| {
            matches!(
                event,
                TransportEvent::Disconnected {
                    reason: DisconnectReason::RemoteClose,
                    ..
                }
            )
        });
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        server_observed_remote_close,
        "server did not observe the immediate-drop client's close frame"
    );
}

#[test]
fn identity_clones_share_a_redacted_zeroizing_key_allocation() {
    let development = QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let identity = development.server_identity();
    let clone = identity.clone();

    assert!(Arc::ptr_eq(&identity.private_key_der, &clone.private_key_der));
    assert_eq!(format!("{:?}", identity.private_key_der), "<redacted private key>");
    assert!(!format!("{identity:?}").contains("PrivatePkcs8KeyDer"));
}

#[test]
fn incompatible_alpn_is_rejected_during_real_handshake() {
    let development = QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let server = local_server(&development.server_identity());
    let trust = development.client_trust();
    let mut rustls_cfg = make_rustls_client_config_with_trust(&trust).expect("rustls client config");
    rustls_cfg.alpn_protocols = vec![b"acacia-game/unsupported".to_vec()];
    let client_cfg = wrap_client_config(rustls_cfg).expect("quinn client config");
    let client = QuicTransport::client_with_config_and_server_name_and_credentials(
        client_cfg,
        Some("localhost".to_string()),
        Some(test_credentials()),
    )
    .expect("mismatched client");

    assert!(!run_handshake(server, client));
}

#[test]
fn pending_handshake_saturation_refuses_without_spawning_a_connection() {
    let development = QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let server = local_server_with_limits(
        &development.server_identity(),
        ServerAdmissionLimits {
            pending_handshakes: 0,
            active_connections: 1,
            sender_queue: 1,
            ..ServerAdmissionLimits::default()
        },
    );
    let client = local_client(&development.client_trust());

    assert!(!run_handshake(server, client));
}

#[test]
fn active_connection_saturation_closes_excess_connection() {
    let development = QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let mut server = local_server_with_limits(
        &development.server_identity(),
        ServerAdmissionLimits {
            pending_handshakes: 2,
            active_connections: 1,
            sender_queue: 1,
            ..ServerAdmissionLimits::default()
        },
    );
    let addr = server.local_addr().expect("server local address");
    let mut first = local_client(&development.client_trust());
    first.connect(addr).expect("first connect issue");

    let first_deadline = Instant::now() + Duration::from_secs(5);
    let mut first_client_connected = false;
    let mut server_connected_count = 0;
    while Instant::now() < first_deadline && !(first_client_connected && server_connected_count == 1) {
        first_client_connected |= poll_events(&mut first)
            .iter()
            .any(|event| matches!(event, TransportEvent::Connected { .. }));
        server_connected_count += poll_events(&mut server)
            .iter()
            .filter(|event| matches!(event, TransportEvent::Connected { .. }))
            .count();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(first_client_connected, "first client did not connect");
    assert_eq!(server_connected_count, 1, "server did not accept first client");
    assert_eq!(server.senders.len(), 1);

    let mut second = local_client(&development.client_trust());
    second.connect(addr).expect("second connect issue");
    let second_deadline = Instant::now() + Duration::from_secs(5);
    let mut second_disconnected = false;
    while Instant::now() < second_deadline && !second_disconnected {
        second_disconnected |= poll_events(&mut second)
            .iter()
            .any(|event| matches!(event, TransportEvent::Disconnected { .. }));
        server_connected_count += poll_events(&mut server)
            .iter()
            .filter(|event| matches!(event, TransportEvent::Connected { .. }))
            .count();
        let _ = poll_events(&mut first);
        std::thread::sleep(Duration::from_millis(10));
    }

    assert!(second_disconnected, "excess client was not closed at active capacity");
    assert_eq!(server_connected_count, 1);
    assert_eq!(server.senders.len(), 1);
}

#[test]
fn sender_publication_saturation_closes_without_waiting_for_engine_poll() {
    let development = QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let mut server = local_server_with_limits(
        &development.server_identity(),
        ServerAdmissionLimits {
            pending_handshakes: 2,
            active_connections: 2,
            sender_queue: 1,
            ..ServerAdmissionLimits::default()
        },
    );
    let addr = server.local_addr().expect("server local address");
    let mut first = local_client(&development.client_trust());
    let mut second = local_client(&development.client_trust());
    first.connect(addr).expect("first connect issue");
    second.connect(addr).expect("second connect issue");

    // Deliberately do not poll the server: one accepted sender fills the
    // publication queue and the other connection must close immediately
    // instead of blocking an accept task on that queue.
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut disconnected_clients = 0;
    let mut first_disconnected = false;
    let mut second_disconnected = false;
    while Instant::now() < deadline && disconnected_clients == 0 {
        if !first_disconnected
            && poll_events(&mut first)
                .iter()
                .any(|event| matches!(event, TransportEvent::Disconnected { .. }))
        {
            first_disconnected = true;
            disconnected_clients += 1;
        }
        if !second_disconnected
            && poll_events(&mut second)
                .iter()
                .any(|event| matches!(event, TransportEvent::Disconnected { .. }))
        {
            second_disconnected = true;
            disconnected_clients += 1;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        disconnected_clients, 1,
        "exactly one excess connection should be closed"
    );

    let server_deadline = Instant::now() + Duration::from_secs(5);
    let mut server_connected_count = 0;
    while Instant::now() < server_deadline && server_connected_count == 0 {
        server_connected_count += poll_events(&mut server)
            .iter()
            .filter(|event| matches!(event, TransportEvent::Connected { .. }))
            .count();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(server_connected_count, 1);
    assert_eq!(server.senders.len(), 1);
}

#[test]
fn exact_pin_rejects_another_valid_development_identity() {
    let expected = QuicLocalDevelopmentIdentity::generate("localhost").expect("expected identity");
    let presented = QuicLocalDevelopmentIdentity::generate("localhost").expect("presented identity");
    let server = local_server(&presented.server_identity());
    let client = local_client(&expected.client_trust());
    assert!(!run_handshake(server, client));
}

#[test]
fn exact_pin_still_enforces_server_name() {
    let development = QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let wrong_name =
        QuicClientTrust::pinned_certificate("not-localhost.invalid", development.certificate_der().to_vec())
            .expect("pin config");
    let server = local_server(&development.server_identity());
    let client = local_client(&wrong_name);
    assert!(!run_handshake(server, client));
}

#[test]
fn a_development_certificate_is_valid_for_the_names_it_was_generated_for() {
    for (generated_for, name, valid) in [
        ("localhost", "localhost", true),
        ("localhost", "127.0.0.1", true),
        ("localhost", "::1", true),
        ("localhost", "game.example", false),
        ("game.example", "game.example", true),
        ("game.example", "localhost", false),
        ("game.example", "127.0.0.1", false),
        ("game.example", "::1", false),
        ("127.0.0.1", "127.0.0.1", true),
        ("127.0.0.1", "localhost", false),
    ] {
        let development = QuicLocalDevelopmentIdentity::generate(generated_for).expect("development identity");
        let trust = QuicClientTrust::pinned_certificate(name, development.certificate_der().to_vec())
            .expect("pinned certificate");
        let server = local_server(&development.server_identity());
        let client = local_client(&trust);
        assert_eq!(run_handshake(server, client), valid, "{generated_for} as {name}");
    }
}

#[test]
fn custom_root_completes_real_handshake() {
    let development = QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let trust =
        QuicClientTrust::custom_roots("localhost", vec![development.certificate_der().to_vec()]).expect("custom root");
    let server = local_server(&development.server_identity());
    let client = local_client(&trust);
    assert!(run_handshake(server, client));
}

#[test]
fn default_webpki_client_rejects_self_signed_server() {
    let development = QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let server = local_server(&development.server_identity());
    let client = QuicTransport::client_with_credentials(test_credentials()).expect("default client");
    assert!(!run_handshake(server, client));
}

#[test]
fn malformed_tls_configuration_is_rejected_before_start() {
    use std::error::Error;

    assert!(matches!(
        QuicClientTrust::webpki_detailed(""),
        Err(QuicConfigError::EmptyServerName)
    ));
    assert!(matches!(
        NetworkServerIdentity::from_der_detailed(Vec::new(), vec![1]),
        Err(QuicConfigError::EmptyCertificateChain)
    ));

    let invalid_name = QuicClientTrust::webpki_detailed("bad host!").unwrap_err();
    assert!(matches!(invalid_name, QuicConfigError::InvalidServerName(_)));
    assert!(
        invalid_name
            .source()
            .and_then(|source| source.downcast_ref::<rustls::pki_types::InvalidDnsNameError>())
            .is_some()
    );

    let invalid_cert = QuicClientTrust::pinned_certificate_detailed("localhost", vec![1, 2, 3]).unwrap_err();
    assert!(matches!(
        invalid_cert,
        QuicConfigError::InvalidCertificate { index: 0, .. }
    ));
    assert!(
        invalid_cert
            .source()
            .and_then(|source| source.downcast_ref::<rustls::Error>())
            .is_some()
    );

    let dev_identity = QuicConfigError::DevelopmentIdentity(rcgen::Error::CouldNotParseCertificate);
    assert!(
        dev_identity
            .source()
            .and_then(|source| source.downcast_ref::<rcgen::Error>())
            .is_some()
    );
}

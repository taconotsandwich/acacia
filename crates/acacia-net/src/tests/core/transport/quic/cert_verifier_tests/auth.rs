use super::*;

#[test]
fn accepted_client_data_is_published_once_with_connected() {
    let development =
        QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let mut server = local_server(&development.server_identity());
    let mut client = local_client(&development.client_trust());
    client
        .connect(server.local_addr().expect("server address"))
        .expect("connect issue");

    let deadline = Instant::now() + Duration::from_secs(5);
    let server_conn = 'handshake: loop {
        for event in poll_events(&mut server) {
            if let TransportEvent::Connected { conn, .. } = event {
                break 'handshake conn;
            }
        }
        let _ = poll_events(&mut client);
        assert!(Instant::now() < deadline, "QUIC handshake timed out");
        std::thread::sleep(Duration::from_millis(10));
    };

    assert_eq!(
        server
            .take_client_data(server_conn)
            .and_then(|data| data.join_ticket),
        expected_client_data().join_ticket
    );
    assert!(server.take_client_data(server_conn).is_none());
}

#[test]
fn unconfigured_factory_has_no_implicit_quic_fallback() {
    let mut factory = EndpointFactory::new(None, None);
    let server_error = factory
        .open(EndpointMode::Server, "127.0.0.1:0".parse().unwrap())
        .err()
        .expect("unconfigured server must fail");
    assert!(server_error.to_string().contains("no transport configured"));
    let client_error = factory
        .open(EndpointMode::Client, "127.0.0.1:9".parse().unwrap())
        .err()
        .expect("unconfigured client must fail");
    assert!(client_error.to_string().contains("no transport configured"));
}

#[test]
fn rejected_credentials_never_publish_connected_on_either_endpoint() {
    let development =
        QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let mut server = local_server(&development.server_identity());
    let address = server.local_addr().expect("server address");
    let mut client = QuicTransport::client_with_trust_and_credentials(
        &development.client_trust(),
        invalid_test_credentials(),
    )
    .expect("client");
    client.connect(address).expect("connect issue");

    let deadline = Instant::now() + Duration::from_secs(5);
    let mut client_rejected = false;
    let mut client_connected = false;
    let mut server_connected = false;
    while Instant::now() < deadline && !client_rejected {
        for event in poll_events(&mut client) {
            client_connected |= matches!(event, TransportEvent::Connected { .. });
            client_rejected |= matches!(
                event,
                TransportEvent::Disconnected {
                    reason: DisconnectReason::AuthRejected(_),
                    ..
                }
            );
        }
        server_connected |= poll_events(&mut server)
            .iter()
            .any(|event| matches!(event, TransportEvent::Connected { .. }));
        std::thread::sleep(Duration::from_millis(10));
    }

    assert!(
        client_rejected,
        "client did not observe authentication rejection"
    );
    assert!(!client_connected, "rejected client published Connected");
    assert!(!server_connected, "server published rejected client");
    assert!(server.senders.is_empty());
}

#[test]
fn oversized_first_stream_credential_is_rejected_before_connected() {
    let development =
        QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let mut server = local_server(&development.server_identity());
    let address = server.local_addr().expect("server address");
    let (runtime, _endpoint, connection) = raw_tls_connection(address, &development.client_trust());

    runtime.block_on(async {
        let (mut send, mut receive) = connection.open_bi().await.expect("auth stream");
        let mut header = [0u8; AUTH_REQUEST_HEADER_BYTES];
        header[..4].copy_from_slice(&AUTH_PROTOCOL_MAGIC.to_be_bytes());
        header[4] = AUTH_PROTOCOL_V1;
        header[5] = JOIN_TICKET_CREDENTIAL_KIND;
        header[6..].copy_from_slice(
            &((crate::core::join_ticket::MAX_JOIN_TICKET_BYTES + 1) as u16).to_be_bytes(),
        );
        send.write_all(&header).await.expect("oversized header");
        send.finish().expect("finish request");
        let mut ack = [0u8; AUTH_ACK_BYTES];
        if receive.read_exact(&mut ack).await.is_ok() {
            assert_eq!(ack[5], AUTH_ACK_REJECTED);
        }
    });

    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(10), connection.closed())
            .await
            .expect("rejected credential connection did not close");
    });
    assert!(
        !poll_events(&mut server)
            .iter()
            .any(|event| matches!(event, TransportEvent::Connected { .. }))
    );
    assert!(server.senders.is_empty());
}

#[test]
fn silent_tls_peer_times_out_without_connected_publication() {
    let development =
        QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let mut server = local_server(&development.server_identity());
    let address = server.local_addr().expect("server address");
    let (runtime, _endpoint, connection) = raw_tls_connection(address, &development.client_trust());

    let timer = acacia_benchmark_support::MeasurementTimer::start();
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(10), connection.closed())
            .await
            .expect("silent authentication connection did not close");
    });
    timer.finish("net.quic.silent-peer-timeout");
    assert!(
        !poll_events(&mut server)
            .iter()
            .any(|event| matches!(event, TransportEvent::Connected { .. }))
    );
    assert!(server.senders.is_empty());
    assert!(connection.close_reason().is_some());
}

#[test]
fn local_development_pin_completes_real_handshake() {
    let development =
        QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let server = local_server(&development.server_identity());
    let client = local_client(&development.client_trust());
    assert!(run_handshake(server, client));
}

#[test]
fn verifier_pool_bounds_stuck_callbacks_queue_and_transport_drop() {
    const WORKERS: usize = 2;
    const QUEUE_CAPACITY: usize = 2;

    let development =
        QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let verifier_pool =
        AuthVerifierPool::new(WORKERS, QUEUE_CAPACITY, "Acacia saturated verifier test")
            .expect("test verifier pool");
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let invocations = Arc::new(AtomicUsize::new(0));
    let authenticator: Arc<dyn AuthHandler> = Arc::new(SaturatingAuthenticator {
        invocations: invocations.clone(),
        entered: entered_tx,
        release: Mutex::new(release_rx),
    });
    let server_config =
        make_server_config(&development.server_identity()).expect("test server configuration");
    let server = QuicTransport::listen_with_config_limits_and_verifier(
        "127.0.0.1:0".parse().expect("loopback address"),
        server_config,
        authenticator.clone(),
        ServerAdmissionLimits::default(),
        verifier_pool.clone(),
    )
    .expect("saturated-verifier server");
    let address = server.local_addr().expect("server local address");
    let mut clients = Vec::with_capacity(WORKERS);
    for _ in 0..WORKERS {
        let mut client = local_client(&development.client_trust());
        client.connect(address).expect("connect issue");
        clients.push(client);
    }
    for _ in 0..WORKERS {
        entered_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("verifier worker did not enter user callback");
    }
    assert_eq!(verifier_pool.started_workers(), WORKERS);
    assert_eq!(invocations.load(Ordering::Acquire), WORKERS);

    for _ in 0..QUEUE_CAPACITY {
        let cancelled = verifier_pool
            .submit(
                authenticator.clone(),
                address,
                Zeroizing::new(TEST_TOKEN.to_vec()),
            )
            .expect("queue verifier request");
        drop(cancelled);
    }
    assert!(matches!(
        verifier_pool.submit(
            authenticator.clone(),
            address,
            Zeroizing::new(TEST_TOKEN.to_vec()),
        ),
        Err(AuthVerifierSubmitError::Saturated)
    ));

    let (drop_finished_tx, drop_finished_rx) = mpsc::channel();
    let drop_handle = std::thread::spawn(move || {
        let timer = acacia_benchmark_support::MeasurementTimer::start();
        drop(server);
        timer.finish("net.quic.verifier-saturated-drop");
        let _ = drop_finished_tx.send(());
    });
    let finished_before_callback_release = drop_finished_rx
        .recv_timeout(Duration::from_secs(10))
        .is_ok();
    for _ in 0..WORKERS {
        let _ = release_tx.send(());
    }
    drop_handle.join().expect("server drop thread");

    let sentinel_authenticator: Arc<dyn AuthHandler> = Arc::new(ExactTokenAuthenticator);
    let sentinel_deadline = Instant::now() + Duration::from_secs(5);
    let sentinel = loop {
        match verifier_pool.submit(
            sentinel_authenticator.clone(),
            address,
            Zeroizing::new(TEST_TOKEN.to_vec()),
        ) {
            Ok(receiver) => break receiver,
            Err(AuthVerifierSubmitError::Saturated) if Instant::now() < sentinel_deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(error) => panic!("sentinel verifier request failed: {error}"),
        }
    };
    assert!(matches!(
        sentinel.blocking_recv().expect("sentinel verifier result"),
        AuthResult::Accept(_)
    ));
    assert!(
        finished_before_callback_release,
        "QUIC transport drop waited for blocked verifier callbacks to be released"
    );
    assert_eq!(verifier_pool.started_workers(), WORKERS);
    assert_eq!(invocations.load(Ordering::Acquire), WORKERS);
    drop(clients);
}

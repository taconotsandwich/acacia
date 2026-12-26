use super::*;

const WAIT: Duration = Duration::from_secs(20);

/// Scaled two-pool inbound budget for wire backpressure tests so real-socket
/// runs exercise the exact pool boundaries without flooding loopback with tens
/// of megabytes.
const TEST_GUARANTEED_PER_CONN: usize = 8 * 1024;
const TEST_PAST_GUARANTEED: usize = TEST_GUARANTEED_PER_CONN + 1;
const TEST_LARGE_FRAME_BYTES: usize = 64 * 1024;
const TEST_STREAMS_PER_CONN: usize = TEST_LARGE_FRAME_BYTES + 32 * 1024;
const TEST_SHARED_BUDGET: usize = 2 * TEST_LARGE_FRAME_BYTES;
const TEST_QUEUE_BUDGET: usize = 4 * TEST_LARGE_FRAME_BYTES;

fn local_server_with_inbound_budget(identity: &NetworkServerIdentity, budget: InboundBudgetLimits) -> QuicTransport {
    local_server_with_limits(
        identity,
        ServerAdmissionLimits {
            inbound_budget: budget,
            ..ServerAdmissionLimits::default()
        },
    )
}

fn test_inbound_budget() -> InboundBudgetLimits {
    InboundBudgetLimits {
        guaranteed: 4 * TEST_GUARANTEED_PER_CONN,
        shared: TEST_SHARED_BUDGET,
        guaranteed_per_connection: TEST_GUARANTEED_PER_CONN,
        streams_per_connection: TEST_STREAMS_PER_CONN,
    }
}

fn authenticated_raw_connection(
    address: SocketAddr,
    trust: &QuicClientTrust,
) -> (Runtime, Endpoint, quinn::Connection) {
    let (runtime, endpoint, connection) = raw_tls_connection(address, trust);
    runtime
        .block_on(authenticate_quic_client(&connection, &test_credentials()))
        .expect("raw client authenticates");
    (runtime, endpoint, connection)
}

/// Sends one length-prefixed frame on a stream of its own, without waiting:
/// a frame the server holds back stalls only its own task. A send cut off
/// by the end of the test is not an error; the reserved bytes the test
/// waits for show what arrived.
fn send_frame(runtime: &Runtime, connection: &quinn::Connection, body: Vec<u8>) {
    let connection = connection.clone();
    runtime.spawn(async move {
        let mut send = connection.open_uni().await?;
        let length = u32::try_from(body.len())?;
        send.write_all(&length.to_be_bytes()).await?;
        send.write_all(&body).await?;
        send.finish()?;
        Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
    });
}

fn wait_for_reserved_bytes(server: &QuicTransport, expected: usize, what: &str) {
    let deadline = Instant::now() + WAIT;
    while server.inbound_byte_budget.reserved_bytes() != expected {
        assert!(
            Instant::now() < deadline,
            "{what}: {} bytes reserved, expected {expected}",
            server.inbound_byte_budget.reserved_bytes()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_peer_that_fills_its_inbound_budget_leaves_the_shared_one_to_others() {
    let development = QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let server = local_server_with_inbound_budget(&development.server_identity(), test_inbound_budget());
    let address = server.local_addr().expect("server address");

    // Enough large frames to fill the whole shared budget, none of which the
    // engine takes, since the server is never polled. The peer's own stream
    // budget has room for one of them.
    let (flood_runtime, _flood_endpoint, flood) = authenticated_raw_connection(address, &development.client_trust());
    for _ in 0..TEST_QUEUE_BUDGET / TEST_LARGE_FRAME_BYTES {
        send_frame(&flood_runtime, &flood, vec![0; TEST_LARGE_FRAME_BYTES]);
    }
    wait_for_reserved_bytes(&server, TEST_LARGE_FRAME_BYTES, "the flooding peer holds one frame");

    let (runtime, _endpoint, connection) = authenticated_raw_connection(address, &development.client_trust());
    send_frame(&runtime, &connection, vec![7; TEST_PAST_GUARANTEED]);
    wait_for_reserved_bytes(
        &server,
        TEST_LARGE_FRAME_BYTES + TEST_PAST_GUARANTEED,
        "another peer's frame is reserved beside the flooding peer's",
    );
}

#[test]
fn peers_that_fill_the_shared_budget_leave_another_its_guaranteed_bytes() {
    let development = QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let server = local_server_with_inbound_budget(&development.server_identity(), test_inbound_budget());
    let address = server.local_addr().expect("server address");

    // The engine takes nothing, since the server is never polled, so what
    // these peers fill stays full.
    let floods: Vec<_> = (0..TEST_QUEUE_BUDGET / TEST_LARGE_FRAME_BYTES)
        .map(|_| {
            let peer = authenticated_raw_connection(address, &development.client_trust());
            send_frame(&peer.0, &peer.2, vec![0; TEST_LARGE_FRAME_BYTES]);
            peer
        })
        .collect();
    wait_for_reserved_bytes(&server, TEST_SHARED_BUDGET, "the flooding peers fill the budget");

    let (runtime, _endpoint, connection) = authenticated_raw_connection(address, &development.client_trust());
    send_frame(&runtime, &connection, vec![7]);
    wait_for_reserved_bytes(
        &server,
        TEST_SHARED_BUDGET + 1,
        "another peer's small frame is reserved all the same",
    );
    drop(floods);
}

#[test]
fn a_peer_that_holds_a_maximum_frame_still_has_shared_room_for_a_smaller_one() {
    let development = QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let server = local_server_with_inbound_budget(&development.server_identity(), test_inbound_budget());
    let address = server.local_addr().expect("server address");
    let (runtime, _endpoint, connection) = authenticated_raw_connection(address, &development.client_trust());

    send_frame(&runtime, &connection, vec![0; TEST_LARGE_FRAME_BYTES]);
    wait_for_reserved_bytes(&server, TEST_LARGE_FRAME_BYTES, "the large frame is held");
    send_frame(&runtime, &connection, vec![7; TEST_PAST_GUARANTEED]);
    wait_for_reserved_bytes(
        &server,
        TEST_LARGE_FRAME_BYTES + TEST_PAST_GUARANTEED,
        "the peer's smaller frame is reserved beside its large one",
    );
}

#[test]
fn a_frame_body_that_stalls_closes_the_connection_however_long_the_frame() {
    let development = QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let mut server = local_server(&development.server_identity());
    let address = server.local_addr().expect("server address");
    let (runtime, _endpoint, connection) = authenticated_raw_connection(address, &development.client_trust());

    let sent = [0; 10];
    let close = runtime.block_on(async {
        let mut send = connection.open_uni().await.expect("frame stream");
        send.write_all(&(MAX_FRAME_BYTES as u32).to_be_bytes())
            .await
            .expect("frame length");
        send.write_all(&sent).await.expect("the start of the body");
        // The stream stays open, so only the deadline ends the wait: the one
        // of the bytes that arrived, not of the frame's whole length.
        let close = tokio::time::timeout(
            frame_body_deadline(sent.len()) + Duration::from_secs(5),
            connection.closed(),
        )
        .await
        .expect("the server closes a connection whose frame body stalls");
        drop(send);
        close
    });
    assert!(
        matches!(
            &close,
            quinn::ConnectionError::ApplicationClosed(closed)
                if closed.error_code == FRAME_DEADLINE_CLOSE_CODE.into()
                    && closed.reason.as_ref() == FRAME_DEADLINE_REASON
        ),
        "unexpected close: {close}"
    );

    let deadline = Instant::now() + WAIT;
    let mut disconnected = false;
    while !disconnected {
        assert!(Instant::now() < deadline, "the server never reported the disconnect");
        disconnected = poll_events(&mut server)
            .iter()
            .any(|event| matches!(event, TransportEvent::Disconnected { .. }));
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn concurrent_frames_sharing_the_slowest_link_do_not_miss_the_body_deadline() {
    const WAITING_BYTES: usize = 64;
    const ACTIVE_CHUNKS: usize = 3;
    const ACTIVE_BYTES: usize = ACTIVE_CHUNKS * FRAME_BODY_MIN_BYTES_PER_SECOND;

    let development = QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let mut server = local_server(&development.server_identity());
    let address = server.local_addr().expect("server address");
    let (runtime, _endpoint, connection) = authenticated_raw_connection(address, &development.client_trust());

    let mut waiting = runtime.block_on(async {
        let mut send = connection.open_uni().await.expect("waiting stream");
        send.write_all(&(WAITING_BYTES as u32).to_be_bytes())
            .await
            .expect("waiting frame length");
        send
    });
    wait_for_reserved_bytes(&server, WAITING_BYTES, "the waiting stream reserved its frame");

    let mut active = runtime.block_on(async {
        let mut send = connection.open_uni().await.expect("active stream");
        send.write_all(&(ACTIVE_BYTES as u32).to_be_bytes())
            .await
            .expect("active frame length");
        send
    });
    wait_for_reserved_bytes(
        &server,
        WAITING_BYTES + ACTIVE_BYTES,
        "both concurrent frames hold their reservations",
    );

    runtime.block_on(async {
        for index in 0..ACTIVE_CHUNKS {
            active
                .write_all(&vec![5; FRAME_BODY_MIN_BYTES_PER_SECOND])
                .await
                .expect("active chunk");
            if index + 1 < ACTIVE_CHUNKS {
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
        active.finish().expect("finish active stream");
        tokio::time::sleep(Duration::from_secs(2)).await;
        waiting
            .write_all(&[9; WAITING_BYTES])
            .await
            .expect("waiting body after base deadline");
        waiting.finish().expect("finish waiting stream");
    });

    let mut received_lengths = Vec::new();
    let deadline = Instant::now() + WAIT;
    while received_lengths.len() < 2 {
        assert!(
            Instant::now() < deadline,
            "only {} of 2 concurrent frames arrived",
            received_lengths.len()
        );
        for event in poll_events(&mut server) {
            match event {
                TransportEvent::Received { bytes, .. } => received_lengths.push(bytes.len()),
                TransportEvent::Disconnected { reason, .. } => {
                    panic!("concurrent stream connection closed unexpectedly: {reason:?}");
                }
                TransportEvent::Connected { .. } => {}
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    received_lengths.sort_unstable();
    assert_eq!(received_lengths, vec![WAITING_BYTES, ACTIVE_BYTES]);
}

/// Sends one frame as `send_frame` does, adding to `accepted` the bytes of
/// its body the server's flow control has let the stream take so far.
fn send_counted_frame(runtime: &Runtime, connection: &quinn::Connection, body: Vec<u8>, accepted: Arc<AtomicUsize>) {
    let connection = connection.clone();
    runtime.spawn(async move {
        let mut send = connection.open_uni().await?;
        let length = u32::try_from(body.len())?;
        send.write_all(&length.to_be_bytes()).await?;
        let mut written = 0;
        while written < body.len() {
            let taken = send.write(&body[written..]).await?;
            written += taken;
            accepted.fetch_add(taken, Ordering::Relaxed);
        }
        send.finish()?;
        Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
    });
}

#[test]
fn a_peer_parks_no_more_than_a_stream_window_behind_each_frame_that_waits() {
    const FRAME_BYTES: usize = 2 * STREAM_RECEIVE_WINDOW as usize;
    const TAKEN: usize = 2;
    const STREAMS_BUDGET: usize = TAKEN * FRAME_BYTES + TEST_PAST_GUARANTEED;

    let development = QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let server = local_server_with_inbound_budget(
        &development.server_identity(),
        InboundBudgetLimits {
            guaranteed: 4 * TEST_GUARANTEED_PER_CONN,
            shared: 2 * STREAMS_BUDGET,
            guaranteed_per_connection: TEST_GUARANTEED_PER_CONN,
            streams_per_connection: STREAMS_BUDGET,
        },
    );
    let address = server.local_addr().expect("server address");
    let (runtime, _endpoint, connection) = authenticated_raw_connection(address, &development.client_trust());

    // Twice the frames the peer's inbound budget takes, each on a stream of
    // its own. The server is never polled, so the budget stays taken and the
    // frames past it wait for their reservation, unread.
    let taken = STREAMS_BUDGET / FRAME_BYTES;
    let accepted = Arc::new(AtomicUsize::new(0));
    for _ in 0..2 * taken {
        send_counted_frame(&runtime, &connection, vec![0; FRAME_BYTES], accepted.clone());
    }
    wait_for_reserved_bytes(
        &server,
        taken * FRAME_BYTES,
        "the peer's frames fill its inbound budget",
    );

    // The frames that have their reservation arrive whole. Then the peer goes
    // on sending until the window of every waiting stream is full: wait until
    // the server has let it send nothing for a while.
    let read = taken * FRAME_BYTES;
    let deadline = Instant::now() + WAIT;
    let mut sent = accepted.load(Ordering::Relaxed);
    let mut quiet_since = Instant::now();
    while sent < read || quiet_since.elapsed() < Duration::from_secs(1) {
        assert!(
            Instant::now() < deadline,
            "the peer sent {sent} of {read} reserved bytes, or never stopped sending"
        );
        std::thread::sleep(Duration::from_millis(20));
        let now = accepted.load(Ordering::Relaxed);
        if now != sent {
            sent = now;
            quiet_since = Instant::now();
        }
    }
    let parked = taken * STREAM_RECEIVE_WINDOW as usize;
    assert!(
        sent <= read + parked,
        "the peer sent {sent} bytes: {read} are read, and {parked} may wait unread"
    );
}

#[test]
fn a_reliable_stream_arrives_whole_past_a_full_queue() {
    let development = QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let mut server = local_server(&development.server_identity());
    let address = server.local_addr().expect("server address");

    let numbers = 0..u32::try_from(INBOUND_QUEUE_CAPACITY).unwrap() + 1000;
    let frames: Vec<u8> = numbers
        .clone()
        .flat_map(|number| [4_u32.to_be_bytes(), number.to_be_bytes()].concat())
        .collect();
    let (runtime, _endpoint, connection) = authenticated_raw_connection(address, &development.client_trust());
    let sender = connection.clone();
    runtime.spawn(async move {
        let mut send = sender.open_uni().await?;
        send.write_all(&frames).await?;
        send.finish()?;
        Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
    });
    let deadline = Instant::now() + WAIT;
    while server.inbound_rx.len() < INBOUND_QUEUE_CAPACITY {
        assert!(Instant::now() < deadline, "{} events queued", server.inbound_rx.len());
        std::thread::sleep(Duration::from_millis(10));
    }

    let mut received = Vec::new();
    let deadline = Instant::now() + WAIT;
    while received.len() < numbers.len() {
        assert!(
            Instant::now() < deadline,
            "{} of {} frames arrived",
            received.len(),
            numbers.len()
        );
        let mut events = Vec::new();
        server.poll(&mut TransportContext::new(&mut events, Duration::ZERO));
        received.extend(events.into_iter().filter_map(|event| match event {
            TransportEvent::Received { bytes, .. } => Some(u32::from_be_bytes(bytes.as_ref().try_into().unwrap())),
            _ => None,
        }));
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(received.into_iter().eq(numbers), "the frames arrive in order");
}

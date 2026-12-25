use super::*;

const WAIT: Duration = Duration::from_secs(20);

/// The smallest frame that never fits in a connection's guaranteed bytes.
const PAST_GUARANTEED: usize = INBOUND_GUARANTEED_BYTES_PER_CONNECTION + 1;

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
    let server = local_server(&development.server_identity());
    let address = server.local_addr().expect("server address");

    // Enough maximum-size frames to fill the whole shared budget, none of
    // which the engine takes, since the server is never polled. The peer's
    // own budget has room for one of them.
    let (flood_runtime, _flood_endpoint, flood) = authenticated_raw_connection(address, &development.client_trust());
    for _ in 0..INBOUND_QUEUE_BYTE_BUDGET / MAX_FRAME_BYTES {
        send_frame(&flood_runtime, &flood, vec![0; MAX_FRAME_BYTES]);
    }
    wait_for_reserved_bytes(&server, MAX_FRAME_BYTES, "the flooding peer holds one frame");

    let (runtime, _endpoint, connection) = authenticated_raw_connection(address, &development.client_trust());
    send_frame(&runtime, &connection, vec![7; PAST_GUARANTEED]);
    wait_for_reserved_bytes(
        &server,
        MAX_FRAME_BYTES + PAST_GUARANTEED,
        "another peer's frame is reserved beside the flooding peer's",
    );
}

#[test]
fn peers_that_fill_the_shared_budget_leave_another_its_guaranteed_bytes() {
    let development = QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let server = local_server(&development.server_identity());
    let address = server.local_addr().expect("server address");

    // The engine takes nothing, since the server is never polled, so what
    // these peers fill stays full.
    let floods: Vec<_> = (0..INBOUND_QUEUE_BYTE_BUDGET / MAX_FRAME_BYTES)
        .map(|_| {
            let peer = authenticated_raw_connection(address, &development.client_trust());
            send_frame(&peer.0, &peer.2, vec![0; MAX_FRAME_BYTES]);
            peer
        })
        .collect();
    wait_for_reserved_bytes(
        &server,
        INBOUND_SHARED_BYTE_BUDGET,
        "the flooding peers fill the budget",
    );

    let (runtime, _endpoint, connection) = authenticated_raw_connection(address, &development.client_trust());
    send_frame(&runtime, &connection, vec![7]);
    wait_for_reserved_bytes(
        &server,
        INBOUND_SHARED_BYTE_BUDGET + 1,
        "another peer's small frame is reserved all the same",
    );
    drop(floods);
}

#[test]
fn a_peer_that_holds_a_maximum_frame_still_has_shared_room_for_a_smaller_one() {
    let development = QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let server = local_server(&development.server_identity());
    let address = server.local_addr().expect("server address");
    let (runtime, _endpoint, connection) = authenticated_raw_connection(address, &development.client_trust());

    send_frame(&runtime, &connection, vec![0; MAX_FRAME_BYTES]);
    wait_for_reserved_bytes(&server, MAX_FRAME_BYTES, "the maximum-size frame is held");
    send_frame(&runtime, &connection, vec![7; PAST_GUARANTEED]);
    wait_for_reserved_bytes(
        &server,
        MAX_FRAME_BYTES + PAST_GUARANTEED,
        "the peer's smaller frame is reserved beside its maximum-size one",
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
    const FRAME_BYTES: usize = 2 * 1024 * 1024;
    let development = QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
    let server = local_server(&development.server_identity());
    let address = server.local_addr().expect("server address");
    let (runtime, _endpoint, connection) = authenticated_raw_connection(address, &development.client_trust());

    // Twice the frames the peer's inbound budget takes, each on a stream of
    // its own. The server is never polled, so the budget stays taken and the
    // frames past it wait for their reservation, unread.
    let taken = INBOUND_BYTE_BUDGET_PER_CONNECTION / FRAME_BYTES;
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

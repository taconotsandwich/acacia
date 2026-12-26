use super::*;

use std::time::Duration;

const MIB: usize = 1024 * 1024;

fn inert_client() -> QuicTransport {
    QuicTransport::client_with_credentials(
        NetworkCredentials::join_ticket(vec![0x5A; 93]).expect("bounded test credential"),
    )
    .expect("client transport")
}

#[test]
fn large_outbound_commands_apply_backpressure_and_release_on_drop() {
    let mut transport = inert_client();
    let conn = 9001;
    let (commands, command_rx) = flume::bounded(4);
    let byte_budget = ByteBudget::new(OUTBOUND_BYTE_BUDGET_PER_CONNECTION);
    transport.senders.insert(
        conn,
        ConnectionSender {
            commands,
            byte_budget: byte_budget.clone(),
            shutdown: watch::channel(false).0,
            authenticated: Arc::new(AtomicBool::new(true)),
            driver_finished: None,
        },
    );

    transport
        .send(conn, ChannelKind::ReliableOrdered, Bytes::from(vec![0; 12 * MIB]))
        .expect("first large command fits");
    assert_eq!(byte_budget.reserved_bytes(), 12 * MIB);

    let error = transport
        .send(conn, ChannelKind::ReliableOrdered, Bytes::from(vec![0; 8 * MIB]))
        .expect_err("combined commands exceed per-connection budget");
    assert!(matches!(error, TransportError::Backpressure));
    assert_eq!(byte_budget.reserved_bytes(), 12 * MIB);

    drop(command_rx.try_recv().expect("queued command"));
    assert_eq!(byte_budget.reserved_bytes(), 0);
    transport
        .send(conn, ChannelKind::ReliableOrdered, Bytes::from(vec![0; 8 * MIB]))
        .expect("released reservation can be reused");
    drop(command_rx.try_recv().expect("replacement command"));
    assert_eq!(byte_budget.reserved_bytes(), 0);
}

#[test]
fn disconnect_is_nonblocking_when_command_queue_is_saturated() {
    let mut transport = inert_client();
    let conn = 9003;
    let (commands, command_rx) = flume::bounded(1);
    let byte_budget = ByteBudget::new(OUTBOUND_BYTE_BUDGET_PER_CONNECTION);
    let (shutdown, mut shutdown_rx) = watch::channel(false);
    let (driver_finished_tx, driver_finished_rx) = mpsc::channel();
    transport.senders.insert(
        conn,
        ConnectionSender {
            commands,
            byte_budget: byte_budget.clone(),
            shutdown,
            authenticated: Arc::new(AtomicBool::new(true)),
            driver_finished: Some(driver_finished_rx),
        },
    );
    transport
        .send(conn, ChannelKind::ReliableOrdered, Bytes::from(vec![0; MIB]))
        .expect("fill one-slot command queue");

    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let handle = std::thread::spawn(move || {
        transport.disconnect(conn);
        let _ = done_tx.send(());
        transport
    });
    assert!(
        done_rx.recv_timeout(Duration::from_secs(1)).is_ok(),
        "disconnect blocked on a saturated command queue"
    );
    assert!(*shutdown_rx.borrow_and_update());

    let transport = handle.join().expect("disconnect thread");
    driver_finished_tx.send(()).expect("complete inert connection driver");
    drop(command_rx);
    assert_eq!(byte_budget.reserved_bytes(), 0);
    drop(transport);
}

#[test]
fn transport_drop_is_nonblocking_when_command_queue_is_saturated() {
    let mut transport = inert_client();
    let conn = 9004;
    let (commands, command_rx) = flume::bounded(1);
    let byte_budget = ByteBudget::new(OUTBOUND_BYTE_BUDGET_PER_CONNECTION);
    let (driver_finished_tx, driver_finished_rx) = mpsc::channel();
    let mut stalled_driver_txs = vec![driver_finished_tx];
    transport.senders.insert(
        conn,
        ConnectionSender {
            commands,
            byte_budget: byte_budget.clone(),
            shutdown: watch::channel(false).0,
            authenticated: Arc::new(AtomicBool::new(true)),
            driver_finished: Some(driver_finished_rx),
        },
    );
    transport
        .send(conn, ChannelKind::ReliableOrdered, Bytes::from(vec![0; MIB]))
        .expect("fill one-slot command queue");

    for extra_conn in 9005..9025 {
        let (commands, _commands_rx) = flume::bounded(1);
        let (driver_finished_tx, driver_finished_rx) = mpsc::channel();
        stalled_driver_txs.push(driver_finished_tx);
        transport.senders.insert(
            extra_conn,
            ConnectionSender {
                commands,
                byte_budget: ByteBudget::new(OUTBOUND_BYTE_BUDGET_PER_CONNECTION),
                shutdown: watch::channel(false).0,
                authenticated: Arc::new(AtomicBool::new(true)),
                driver_finished: Some(driver_finished_rx),
            },
        );
    }

    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let handle = std::thread::spawn(move || {
        drop(transport);
        let _ = done_tx.send(());
    });
    let finished_within_aggregate_deadline = done_rx.recv_timeout(Duration::from_secs(3)).is_ok();
    drop(stalled_driver_txs);
    handle.join().expect("drop thread");
    assert!(
        finished_within_aggregate_deadline,
        "transport drop multiplied the shared deadline across stalled drivers"
    );
    drop(command_rx);
    assert_eq!(byte_budget.reserved_bytes(), 0);
}

#[test]
fn transport_drop_inside_unrelated_tokio_context_is_bounded() {
    let outer_runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("outer Tokio runtime");
    let started = Instant::now();

    outer_runtime.block_on(async {
        drop(inert_client());
    });

    assert!(
        started.elapsed() < Duration::from_secs(3),
        "dropping QUIC transport inside Tokio exceeded the shutdown bound"
    );
}

#[test]
fn outbound_frame_larger_than_wire_limit_is_rejected_without_reservation() {
    let mut transport = inert_client();
    let conn = 9002;
    let (commands, _command_rx) = flume::bounded(1);
    let byte_budget = ByteBudget::new(OUTBOUND_BYTE_BUDGET_PER_CONNECTION);
    transport.senders.insert(
        conn,
        ConnectionSender {
            commands,
            byte_budget: byte_budget.clone(),
            shutdown: watch::channel(false).0,
            authenticated: Arc::new(AtomicBool::new(true)),
            driver_finished: None,
        },
    );

    let error = transport
        .send(
            conn,
            ChannelKind::ReliableOrdered,
            Bytes::from(vec![0; MAX_FRAME_BYTES + 1]),
        )
        .expect_err("oversized frame must fail");
    assert!(matches!(error, TransportError::Backend(_)));
    assert_eq!(byte_budget.reserved_bytes(), 0);
}

#[test]
fn inbound_reservation_is_released_when_poll_hands_event_to_engine() {
    let mut transport = inert_client();
    let payload = Bytes::from(vec![0; 8 * MIB]);
    let reservation = transport
        .inbound_byte_budget
        .connection()
        .try_reserve(payload.len())
        .expect("inbound reservation");
    assert!(
        transport
            .inbound_tx
            .try_send(QueuedInboundEvent {
                event: TransportEvent::Received {
                    conn: 1,
                    channel: ChannelKind::ReliableOrdered,
                    bytes: payload,
                },
                _reservation: Some(reservation),
                accepted: None,
            })
            .is_ok(),
        "queue inbound event"
    );
    assert_eq!(transport.inbound_byte_budget.reserved_bytes(), 8 * MIB);

    let mut events = Vec::new();
    transport.poll(&mut TransportContext::new(&mut events, Duration::ZERO));
    assert_eq!(events.len(), 1);
    assert_eq!(transport.inbound_byte_budget.reserved_bytes(), 0);
}

#[test]
fn accepted_sender_and_principal_are_installed_before_connected_is_observable() {
    let mut transport = inert_client();
    let conn = 77;
    let addr = "127.0.0.1:7777".parse().unwrap();
    let (commands, _command_rx) = flume::bounded(1);
    let (shutdown, _shutdown_rx) = watch::channel(false);
    let publication_budget = Arc::new(Semaphore::new(1));
    let publication_permit = publication_budget
        .clone()
        .try_acquire_owned()
        .expect("publication permit");
    let expected = ClientData::default();
    assert!(
        transport
            .inbound_tx
            .try_send(QueuedInboundEvent::accepted(
                conn,
                addr,
                ConnectionSender {
                    commands,
                    byte_budget: ByteBudget::new(1024),
                    shutdown,
                    authenticated: Arc::new(AtomicBool::new(true)),
                    driver_finished: None,
                },
                expected.clone(),
                publication_permit,
            ))
            .is_ok(),
        "accepted publication"
    );
    assert_eq!(publication_budget.available_permits(), 0);

    let mut events = Vec::new();
    transport.poll(&mut TransportContext::new(&mut events, Duration::ZERO));

    assert!(transport.senders.contains_key(&conn));
    assert_eq!(
        transport
            .take_client_data(conn)
            .expect("authenticated principal")
            .join_ticket,
        expected.join_ticket
    );
    assert!(matches!(
        events.as_slice(),
        [TransportEvent::Connected {
            conn: event_conn,
            addr: event_addr,
        }] if *event_conn == conn && *event_addr == addr
    ));
    assert_eq!(publication_budget.available_permits(), 1);
}

#[tokio::test]
async fn a_poll_takes_no_more_than_a_full_queue_however_many_events_wait() {
    let mut transport = inert_client();
    let event = |conn| {
        QueuedInboundEvent::lifecycle(TransportEvent::Connected {
            conn,
            addr: "127.0.0.1:1".parse().unwrap(),
        })
    };
    for conn in 0..INBOUND_QUEUE_CAPACITY as u64 {
        assert!(transport.inbound_tx.try_send(event(conn)).is_ok());
    }
    let sender = transport.inbound_tx.clone();
    let waiting = tokio::spawn(async move { sender.send_async(event(u64::MAX)).await.is_ok() });
    tokio::task::yield_now().await;
    assert!(!waiting.is_finished(), "the queue is full");

    let mut events = Vec::new();
    transport.poll(&mut TransportContext::new(&mut events, Duration::ZERO));
    assert_eq!(events.len(), INBOUND_QUEUE_CAPACITY);
    assert_eq!(transport.inbound_rx.len(), 1);
}

#[test]
fn datagram_is_dropped_nonblocking_when_inbound_byte_budget_is_full() {
    let transport = inert_client();
    let budget = transport.inbound_byte_budget.connection();
    let held = [INBOUND_GUARANTEED_BYTES_PER_CONNECTION, INBOUND_SHARED_BYTE_BUDGET].map(|bytes| {
        budget
            .try_reserve(bytes)
            .expect("fill the connection's bytes and the shared ones")
    });
    let last_warn: LastWarn = Arc::new(Mutex::new(None));

    assert!(try_send_received(
        &transport.inbound_tx,
        &budget,
        1,
        &last_warn,
        TransportEvent::Received {
            conn: 1,
            channel: ChannelKind::Unreliable,
            bytes: Bytes::from_static(b"dropped"),
        },
    ));
    assert!(transport.inbound_rx.is_empty());
    drop(held);
    assert_eq!(transport.inbound_byte_budget.reserved_bytes(), 0);
}

#[test]
fn a_datagram_is_kept_while_other_peers_fill_the_shared_bytes() {
    let transport = inert_client();
    let _others = transport
        .inbound_byte_budget
        .connection()
        .try_reserve(INBOUND_SHARED_BYTE_BUDGET)
        .expect("fill the shared bytes");
    let last_warn: LastWarn = Arc::new(Mutex::new(None));

    assert!(try_send_received(
        &transport.inbound_tx,
        &transport.inbound_byte_budget.connection(),
        1,
        &last_warn,
        TransportEvent::Received {
            conn: 1,
            channel: ChannelKind::Unreliable,
            bytes: Bytes::from_static(b"kept"),
        },
    ));
    assert_eq!(transport.inbound_rx.len(), 1);
}

#[tokio::test]
async fn a_waiting_frame_takes_the_guaranteed_or_the_shared_bytes_that_free_up_first() {
    for own_frees_up in [true, false] {
        let inbound = InboundBudget::new();
        let budget = inbound.connection();
        let own = budget
            .try_reserve(INBOUND_GUARANTEED_BYTES_PER_CONNECTION)
            .expect("the connection's guaranteed bytes");
        let shared = inbound
            .connection()
            .try_reserve(INBOUND_SHARED_BYTE_BUDGET)
            .expect("the shared bytes");
        let waiter = tokio::spawn(async move { budget.reserve(1).await });
        tokio::task::yield_now().await;
        assert!(!waiter.is_finished(), "nothing is free");

        let (freed, still_held) = if own_frees_up { (own, shared) } else { (shared, own) };
        drop(freed);
        let frame = waiter.await.expect("waiter task").expect("the frame's byte");
        drop((still_held, frame));
        assert_eq!(inbound.reserved_bytes(), 0);
    }
}

#[tokio::test]
async fn a_connection_budget_holds_a_maximum_frame_and_a_smaller_shared_one() {
    let inbound = InboundBudget::new();
    let budget = inbound.connection();
    let large = budget
        .reserve(MAX_FRAME_BYTES)
        .await
        .expect("a connection reserves a maximum-size frame");
    let smaller = budget
        .reserve(INBOUND_GUARANTEED_BYTES_PER_CONNECTION + 1)
        .await
        .expect("the connection still has shared room past its guaranteed bytes");
    assert_eq!(
        inbound.reserved_bytes(),
        MAX_FRAME_BYTES + INBOUND_GUARANTEED_BYTES_PER_CONNECTION + 1
    );
    drop((large, smaller));
    assert_eq!(inbound.reserved_bytes(), 0);
}

#[tokio::test]
async fn a_frame_larger_than_a_connection_may_hold_is_refused_at_once() {
    let inbound = InboundBudget::new();
    let refused = inbound
        .connection()
        .reserve(INBOUND_BYTE_BUDGET_PER_CONNECTION + 1)
        .await;
    assert!(refused.is_none());
    assert_eq!(inbound.reserved_bytes(), 0);
}

#[test]
fn guaranteed_bytes_of_closed_connections_stay_within_the_whole_budget() {
    let inbound = InboundBudget::new();
    // More connections than a server has at once, each closed with its frames
    // still waiting for `poll`.
    let connections = 2 * INBOUND_QUEUE_BYTE_BUDGET / INBOUND_GUARANTEED_BYTES_PER_CONNECTION;
    let waiting: Vec<_> = (0..connections)
        .map_while(|_| {
            inbound
                .connection()
                .try_reserve(INBOUND_GUARANTEED_BYTES_PER_CONNECTION)
        })
        .collect();
    assert!(waiting.len() >= MAX_ACCEPTED_CONNECTIONS);
    assert!(waiting.len() < connections, "the budget has an end");
    assert!(inbound.reserved_bytes() <= INBOUND_QUEUE_BYTE_BUDGET);
}

#[test]
fn a_frame_body_deadline_grows_with_the_frame() {
    assert_eq!(frame_body_deadline(0), FRAME_BODY_DEADLINE_BASE);
    assert_eq!(
        frame_body_deadline(FRAME_BODY_MIN_BYTES_PER_SECOND / 2),
        FRAME_BODY_DEADLINE_BASE + Duration::from_millis(500)
    );
    assert_eq!(
        frame_body_deadline(MAX_FRAME_BYTES),
        FRAME_BODY_DEADLINE_BASE + Duration::from_secs(256)
    );
}

/// The slack a paused clock's timers fire within.
const TIMER_SLACK: Duration = Duration::from_millis(1);

#[tokio::test(start_paused = true)]
async fn a_frame_body_that_never_starts_is_late_after_the_base_however_long_the_frame() {
    let (_peer, mut recv) = tokio::io::duplex(64);
    let mut payload = vec![0; MAX_FRAME_BYTES];
    let reserved_at = tokio::time::Instant::now();

    let progress = ConnectionBodyProgress::new(INBOUND_BYTE_BUDGET_PER_CONNECTION);
    let read = read_frame_body(&mut recv, &mut payload, &progress).await;

    assert!(matches!(read, Err(FrameBodyError::Late)), "{read:?}");
    let waited = reserved_at.elapsed();
    assert!(
        (FRAME_BODY_DEADLINE_BASE..=FRAME_BODY_DEADLINE_BASE + TIMER_SLACK).contains(&waited),
        "waited {waited:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_frame_body_that_stalls_is_late_by_the_deadline_of_what_arrived() {
    use tokio::io::AsyncWriteExt;

    let arrived = FRAME_BODY_MIN_BYTES_PER_SECOND * 3;
    let (mut peer, mut recv) = tokio::io::duplex(arrived);
    let mut payload = vec![0; MAX_FRAME_BYTES];
    let reserved_at = tokio::time::Instant::now();
    peer.write_all(&vec![7; arrived]).await.expect("the start of the body");

    let progress = ConnectionBodyProgress::new(INBOUND_BYTE_BUDGET_PER_CONNECTION);
    let read = read_frame_body(&mut recv, &mut payload, &progress).await;

    assert!(matches!(read, Err(FrameBodyError::Late)), "{read:?}");
    let waited = reserved_at.elapsed();
    let due = FRAME_BODY_DEADLINE_BASE + Duration::from_secs(3);
    assert!((due..=due + TIMER_SLACK).contains(&waited), "waited {waited:?}");
}

#[tokio::test(start_paused = true)]
async fn a_frame_body_that_keeps_to_the_slowest_link_arrives_whole() {
    use tokio::io::AsyncWriteExt;

    let seconds = 20;
    let (mut peer, mut recv) = tokio::io::duplex(FRAME_BODY_MIN_BYTES_PER_SECOND);
    let mut payload = vec![0; FRAME_BODY_MIN_BYTES_PER_SECOND * seconds];
    let sender = tokio::spawn(async move {
        for _ in 0..seconds {
            tokio::time::sleep(Duration::from_secs(1)).await;
            peer.write_all(&vec![7; FRAME_BODY_MIN_BYTES_PER_SECOND])
                .await
                .expect("a second of the body");
        }
        peer
    });

    let progress = ConnectionBodyProgress::new(INBOUND_BYTE_BUDGET_PER_CONNECTION);
    let read = read_frame_body(&mut recv, &mut payload, &progress).await;

    assert!(read.is_ok(), "{read:?}");
    assert!(payload.iter().all(|byte| *byte == 7));
    sender.await.expect("the sender finishes");
}

#[tokio::test(start_paused = true)]
async fn a_frame_body_whose_stream_ends_early_is_a_read_error() {
    use tokio::io::AsyncWriteExt;

    let (mut peer, mut recv) = tokio::io::duplex(64);
    let mut payload = vec![0; 32];
    peer.write_all(&[7; 10]).await.expect("the start of the body");
    drop(peer);

    let progress = ConnectionBodyProgress::new(INBOUND_BYTE_BUDGET_PER_CONNECTION);
    let read = read_frame_body(&mut recv, &mut payload, &progress).await;

    assert!(
        matches!(&read, Err(FrameBodyError::Read(error)) if error.kind() == std::io::ErrorKind::UnexpectedEof),
        "{read:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn concurrent_frame_bodies_sharing_the_slowest_link_arrive_whole() {
    use tokio::io::AsyncWriteExt;

    let progress = ConnectionBodyProgress::new(INBOUND_BYTE_BUDGET_PER_CONNECTION);

    // Bytes read before a new frame reserves must never extend that frame's deadline.
    let prior_bytes = FRAME_BODY_MIN_BYTES_PER_SECOND * 5;
    let (mut prior_peer, mut prior_recv) = tokio::io::duplex(prior_bytes);
    prior_peer
        .write_all(&vec![3; prior_bytes])
        .await
        .expect("prior frame body");
    let mut prior_payload = vec![0; prior_bytes];
    assert!(
        read_frame_body(&mut prior_recv, &mut prior_payload, &progress)
            .await
            .is_ok()
    );

    let (_stalled_peer, mut stalled_recv) = tokio::io::duplex(64);
    let mut stalled_payload = vec![0; 64];
    let stalled_start = tokio::time::Instant::now();
    let stalled = read_frame_body(&mut stalled_recv, &mut stalled_payload, &progress).await;
    assert!(matches!(stalled, Err(FrameBodyError::Late)));
    assert!((FRAME_BODY_DEADLINE_BASE..=FRAME_BODY_DEADLINE_BASE + TIMER_SLACK).contains(&stalled_start.elapsed()));

    // Two concurrent frames share one slowest-link pipe sequentially: the second
    // waits longer than `FRAME_BODY_DEADLINE_BASE` while the first keeps arriving.
    let seconds_each = 8;
    let frame_len = FRAME_BODY_MIN_BYTES_PER_SECOND * seconds_each;
    let (mut first_peer, mut first_recv) = tokio::io::duplex(FRAME_BODY_MIN_BYTES_PER_SECOND);
    let (mut second_peer, mut second_recv) = tokio::io::duplex(FRAME_BODY_MIN_BYTES_PER_SECOND);
    let first_progress = progress.clone();
    let second_progress = progress.clone();

    let first_reader = tokio::spawn(async move {
        let mut payload = vec![0; frame_len];
        read_frame_body(&mut first_recv, &mut payload, &first_progress)
            .await
            .map(|()| payload)
    });
    let second_reader = tokio::spawn(async move {
        let mut payload = vec![0; frame_len];
        read_frame_body(&mut second_recv, &mut payload, &second_progress)
            .await
            .map(|()| payload)
    });
    tokio::task::yield_now().await;

    for _ in 0..seconds_each {
        tokio::time::sleep(Duration::from_secs(1)).await;
        first_peer
            .write_all(&vec![5; FRAME_BODY_MIN_BYTES_PER_SECOND])
            .await
            .expect("first stream chunk");
    }
    for _ in 0..seconds_each {
        tokio::time::sleep(Duration::from_secs(1)).await;
        second_peer
            .write_all(&vec![9; FRAME_BODY_MIN_BYTES_PER_SECOND])
            .await
            .expect("second stream chunk");
    }

    let first_payload = first_reader.await.expect("first reader").expect("first frame arrives");
    let second_payload = second_reader
        .await
        .expect("second reader")
        .expect("second frame arrives");
    assert!(first_payload.iter().all(|byte| *byte == 5));
    assert!(second_payload.iter().all(|byte| *byte == 9));
}

#[tokio::test(start_paused = true)]
async fn a_stalled_frame_body_is_late_once_other_streams_exhaust_shared_credit() {
    use tokio::io::AsyncWriteExt;

    let shared_seconds = 3;
    let progress = ConnectionBodyProgress::new(FRAME_BODY_MIN_BYTES_PER_SECOND * shared_seconds);
    let (_stalled_peer, mut stalled_recv) = tokio::io::duplex(64);
    let (mut active_peer, mut active_recv) = tokio::io::duplex(FRAME_BODY_MIN_BYTES_PER_SECOND);

    let active_seconds = 10;
    let active_progress = progress.clone();
    let active_reader = tokio::spawn(async move {
        let mut payload = vec![0; FRAME_BODY_MIN_BYTES_PER_SECOND * active_seconds];
        read_frame_body(&mut active_recv, &mut payload, &active_progress).await
    });
    let active_sender = tokio::spawn(async move {
        for _ in 0..active_seconds {
            tokio::time::sleep(Duration::from_secs(1)).await;
            active_peer
                .write_all(&vec![4; FRAME_BODY_MIN_BYTES_PER_SECOND])
                .await
                .expect("active stream chunk");
        }
        active_peer
    });

    let mut stalled_payload = vec![0; 64];
    let reserved_at = tokio::time::Instant::now();
    let stalled = read_frame_body(&mut stalled_recv, &mut stalled_payload, &progress).await;
    let waited = reserved_at.elapsed();
    let due = FRAME_BODY_DEADLINE_BASE + Duration::from_secs(shared_seconds as u64);
    assert!(matches!(stalled, Err(FrameBodyError::Late)), "{stalled:?}");
    assert!((due..=due + TIMER_SLACK).contains(&waited), "waited {waited:?}");

    assert!(active_reader.await.expect("active reader").is_ok());
    active_sender.await.expect("active sender");
}

#[tokio::test]
async fn stream_reservation_waits_for_inbound_capacity() {
    let budget = ByteBudget::new(4);
    let held = budget.try_reserve(4).expect("fill budget");
    let waiter_budget = budget.clone();
    let waiter = tokio::spawn(async move { waiter_budget.reserve(1).await });

    tokio::task::yield_now().await;
    assert!(!waiter.is_finished(), "stream reservation must backpressure");
    drop(held);
    let reservation = waiter.await.expect("waiter task").expect("reservation after release");
    assert_eq!(budget.reserved_bytes(), 1);
    drop(reservation);
    assert_eq!(budget.reserved_bytes(), 0);
}

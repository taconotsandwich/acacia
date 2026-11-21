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
        .send(
            conn,
            ChannelKind::ReliableOrdered,
            Bytes::from(vec![0; 12 * MIB]),
        )
        .expect("first large command fits");
    assert_eq!(byte_budget.reserved_bytes(), 12 * MIB);

    let error = transport
        .send(
            conn,
            ChannelKind::ReliableOrdered,
            Bytes::from(vec![0; 8 * MIB]),
        )
        .expect_err("combined commands exceed per-connection budget");
    assert!(matches!(error, TransportError::Backpressure));
    assert_eq!(byte_budget.reserved_bytes(), 12 * MIB);

    drop(command_rx.try_recv().expect("queued command"));
    assert_eq!(byte_budget.reserved_bytes(), 0);
    transport
        .send(
            conn,
            ChannelKind::ReliableOrdered,
            Bytes::from(vec![0; 8 * MIB]),
        )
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
        .send(
            conn,
            ChannelKind::ReliableOrdered,
            Bytes::from(vec![0; MIB]),
        )
        .expect("fill one-slot command queue");

    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let handle = std::thread::spawn(move || {
        let timer = acacia_benchmark_support::MeasurementTimer::start();
        transport.disconnect(conn);
        timer.finish("net.quic.saturated-disconnect");
        let _ = done_tx.send(());
        transport
    });
    assert!(
        done_rx.recv_timeout(Duration::from_secs(10)).is_ok(),
        "disconnect blocked on a saturated command queue"
    );
    assert!(*shutdown_rx.borrow_and_update());

    let transport = handle.join().expect("disconnect thread");
    driver_finished_tx
        .send(())
        .expect("complete inert connection driver");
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
        .send(
            conn,
            ChannelKind::ReliableOrdered,
            Bytes::from(vec![0; MIB]),
        )
        .expect("fill one-slot command queue");

    for extra_conn in [9005, 9006] {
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
        let timer = acacia_benchmark_support::MeasurementTimer::start();
        drop(transport);
        timer.finish("net.quic.saturated-drop");
        let _ = done_tx.send(());
    });
    let finished_before_driver_release = done_rx.recv_timeout(Duration::from_secs(10)).is_ok();
    drop(stalled_driver_txs);
    handle.join().expect("drop thread");
    assert!(
        finished_before_driver_release,
        "transport drop waited for stalled drivers to be released"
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
    let transport = inert_client();
    let timer = acacia_benchmark_support::MeasurementTimer::start();
    outer_runtime.block_on(async {
        drop(transport);
    });
    timer.finish("net.quic.tokio-drop");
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
    assert!(matches!(error, TransportError::Other(_)));
    assert_eq!(byte_budget.reserved_bytes(), 0);
}

#[test]
fn inbound_reservation_is_released_when_poll_hands_event_to_engine() {
    let mut transport = inert_client();
    let payload = Bytes::from(vec![0; 8 * MIB]);
    let reservation = transport
        .inbound_byte_budget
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

#[test]
fn datagram_is_dropped_nonblocking_when_inbound_byte_budget_is_full() {
    let transport = inert_client();
    let held = transport
        .inbound_byte_budget
        .try_reserve(INBOUND_QUEUE_BYTE_BUDGET)
        .expect("fill inbound budget");
    let last_warn: LastWarn = Arc::new(Mutex::new(None));

    assert!(try_send_received(
        &transport.inbound_tx,
        &transport.inbound_byte_budget,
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

#[tokio::test]
async fn stream_reservation_waits_for_inbound_capacity() {
    let budget = ByteBudget::new(4);
    let held = budget.try_reserve(4).expect("fill budget");
    let waiter_budget = budget.clone();
    let waiter = tokio::spawn(async move { waiter_budget.reserve(1).await });

    tokio::task::yield_now().await;
    assert!(
        !waiter.is_finished(),
        "stream reservation must backpressure"
    );
    drop(held);
    let reservation = waiter
        .await
        .expect("waiter task")
        .expect("reservation after release");
    assert_eq!(budget.reserved_bytes(), 1);
    drop(reservation);
    assert_eq!(budget.reserved_bytes(), 0);
}

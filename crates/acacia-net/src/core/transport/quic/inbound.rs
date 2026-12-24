use super::*;

pub(super) struct AcceptedConnection {
    pub(super) sender: ConnectionSender,
    pub(super) client_data: ClientData,
    pub(super) _publication_permit: OwnedSemaphorePermit,
}

/// Bytes a received frame holds until `poll` hands it to the engine: its
/// share of the transport's inbound budget and, for a stream frame, of its
/// connection's.
pub(super) struct InboundReservation {
    _transport: ByteReservation,
    _connection: Option<ByteReservation>,
}

impl InboundReservation {
    pub(super) fn datagram(transport: ByteReservation) -> Self {
        Self {
            _transport: transport,
            _connection: None,
        }
    }

    pub(super) fn stream(connection: ByteReservation, transport: ByteReservation) -> Self {
        Self {
            _transport: transport,
            _connection: Some(connection),
        }
    }
}

pub(super) struct QueuedInboundEvent {
    pub(super) event: TransportEvent<QuicConnId>,
    pub(super) _reservation: Option<InboundReservation>,
    pub(super) accepted: Option<AcceptedConnection>,
}

impl QueuedInboundEvent {
    pub(super) fn lifecycle(event: TransportEvent<QuicConnId>) -> Self {
        Self {
            event,
            _reservation: None,
            accepted: None,
        }
    }

    pub(super) fn accepted(
        conn: QuicConnId,
        addr: SocketAddr,
        sender: ConnectionSender,
        client_data: ClientData,
        publication_permit: OwnedSemaphorePermit,
    ) -> Self {
        Self {
            event: TransportEvent::Connected { conn, addr },
            _reservation: None,
            accepted: Some(AcceptedConnection {
                sender,
                client_data,
                _publication_permit: publication_permit,
            }),
        }
    }
}

/// Shared "last warned" timestamp per connection. Drivers and
/// stream readers clone the `Arc` so all overflow logs against a single
/// connection share a single rate-limit window.
pub(super) type LastWarn = Arc<Mutex<Option<Instant>>>;

pub(super) fn take_warning_slot(last_warn: &LastWarn, interval: std::time::Duration) -> bool {
    let mut guard = last_warn.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    let should_warn = match *guard {
        None => true,
        Some(t) => now.duration_since(t) >= interval,
    };
    if should_warn {
        *guard = Some(now);
    }
    should_warn
}

pub(super) async fn wait_for_shutdown(shutdown: &mut watch::Receiver<bool>) {
    if *shutdown.borrow_and_update() {
        return;
    }
    loop {
        if shutdown.changed().await.is_err() || *shutdown.borrow_and_update() {
            return;
        }
    }
}

fn warn_inbound_overflow(last_warn: &LastWarn, conn_id: QuicConnId, reason: &'static str) {
    if take_warning_slot(last_warn, INBOUND_OVERFLOW_WARN_INTERVAL) {
        tracing::warn!(
            target: "acacia_net::transport",
            conn = conn_id,
            reason,
            "inbound queue saturated, dropping frame"
        );
    }
}

/// Datagram path: reserve nonblocking against the transport-wide byte
/// budget, then enqueue. Datagram loss is an expected overload response.
pub(super) fn try_send_received(
    tx: &FlumeSender<QueuedInboundEvent>,
    inbound_byte_budget: &Arc<ByteBudget>,
    conn_id: QuicConnId,
    last_warn: &LastWarn,
    ev: TransportEvent<QuicConnId>,
) -> bool {
    let payload_bytes = match &ev {
        TransportEvent::Received { bytes, .. } => bytes.len(),
        _ => 0,
    };
    let Some(reservation) = inbound_byte_budget.try_reserve(payload_bytes) else {
        warn_inbound_overflow(last_warn, conn_id, "byte budget exhausted");
        return true;
    };
    try_send_received_reserved(tx, conn_id, last_warn, ev, InboundReservation::datagram(reservation))
}

/// Stream path: the caller acquires the byte reservations from the frame
/// length before allocating or reading the body. Queue failure drops the
/// event and releases the reservations through RAII.
pub(super) fn try_send_received_reserved(
    tx: &FlumeSender<QueuedInboundEvent>,
    conn_id: QuicConnId,
    last_warn: &LastWarn,
    ev: TransportEvent<QuicConnId>,
    reservation: InboundReservation,
) -> bool {
    match tx.try_send(QueuedInboundEvent {
        event: ev,
        _reservation: Some(reservation),
        accepted: None,
    }) {
        Ok(()) => true,
        Err(TrySendError::Disconnected(_)) => false,
        Err(TrySendError::Full(_)) => {
            warn_inbound_overflow(last_warn, conn_id, "event count limit reached");
            true
        }
    }
}

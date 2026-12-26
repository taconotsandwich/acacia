use super::*;

pub(super) struct AcceptedConnection {
    pub(super) sender: ConnectionSender,
    pub(super) client_data: ClientData,
    pub(super) _publication_permit: OwnedSemaphorePermit,
}

/// Bytes a received frame holds until `poll` hands it to the engine: its
/// part of one of the transport's two pools and, for all but a datagram in
/// the shared one, of what its connection may hold of that pool.
pub(super) struct InboundReservation {
    _transport: ByteReservation,
    _connection: Option<ByteReservation>,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct InboundBudgetLimits {
    pub(super) guaranteed: usize,
    pub(super) shared: usize,
    pub(super) guaranteed_per_connection: usize,
    pub(super) streams_per_connection: usize,
}

impl Default for InboundBudgetLimits {
    fn default() -> Self {
        Self {
            guaranteed: INBOUND_GUARANTEED_BYTE_BUDGET,
            shared: INBOUND_SHARED_BYTE_BUDGET,
            guaranteed_per_connection: INBOUND_GUARANTEED_BYTES_PER_CONNECTION,
            streams_per_connection: INBOUND_BYTE_BUDGET_PER_CONNECTION,
        }
    }
}

/// The payload bytes of one transport that wait for `poll`, at most
/// `INBOUND_QUEUE_BYTE_BUDGET` in two pools.
pub(super) struct InboundBudget {
    /// The guaranteed bytes of all connections. A connection that closed may
    /// still have frames here until `poll` takes them, so the pool bounds
    /// them together with those of the connection that took its place.
    guaranteed: Arc<ByteBudget>,
    shared: Arc<ByteBudget>,
    guaranteed_per_connection: usize,
    streams_per_connection: usize,
}

impl InboundBudget {
    pub(super) fn new() -> Arc<Self> {
        Self::with_limits(InboundBudgetLimits::default())
    }

    pub(super) fn with_limits(limits: InboundBudgetLimits) -> Arc<Self> {
        Arc::new(Self {
            guaranteed: ByteBudget::new(limits.guaranteed),
            shared: ByteBudget::new(limits.shared),
            guaranteed_per_connection: limits.guaranteed_per_connection,
            streams_per_connection: limits.streams_per_connection,
        })
    }

    /// The part of the budget a new connection takes its frames from.
    pub(super) fn connection(self: &Arc<Self>) -> ConnectionInboundBudget {
        ConnectionInboundBudget {
            own: ByteBudget::new(self.guaranteed_per_connection),
            streams: ByteBudget::new(self.streams_per_connection),
            streams_limit: self.streams_per_connection,
            transport: self.clone(),
        }
    }

    #[cfg(test)]
    pub(super) fn reserved_bytes(&self) -> usize {
        self.guaranteed.reserved_bytes() + self.shared.reserved_bytes()
    }
}

/// What the readers of one connection reserve received bytes from. A frame
/// that fits in the connection's own guaranteed bytes takes them; any other
/// takes its whole length from the shared pool.
#[derive(Clone)]
pub(super) struct ConnectionInboundBudget {
    own: Arc<ByteBudget>,
    /// What the connection's stream frames may hold of the shared pool.
    streams: Arc<ByteBudget>,
    streams_limit: usize,
    transport: Arc<InboundBudget>,
}

impl ConnectionInboundBudget {
    pub(super) fn stream_byte_limit(&self) -> usize {
        self.streams_limit
    }

    /// Reserves a datagram's bytes, or nothing when they are not free now.
    pub(super) fn try_reserve(&self, len: usize) -> Option<InboundReservation> {
        self.try_reserve_own(len).or_else(|| {
            Some(InboundReservation {
                _transport: self.transport.shared.try_reserve(len)?,
                _connection: None,
            })
        })
    }

    fn try_reserve_own(&self, len: usize) -> Option<InboundReservation> {
        let connection = self.own.try_reserve(len)?;
        Some(InboundReservation {
            _transport: self.transport.guaranteed.try_reserve(len)?,
            _connection: Some(connection),
        })
    }

    /// Waits for a stream frame's bytes, from whichever pool has them first.
    /// Every reservation is for a whole frame, so frames that wait on each
    /// other cannot deadlock. A length no pool ever has room for gets `None`.
    pub(super) async fn reserve(&self, len: usize) -> Option<InboundReservation> {
        tokio::select! {
            biased;
            Some(reservation) = Self::reserve_from(&self.own, &self.transport.guaranteed, len) => Some(reservation),
            Some(reservation) = Self::reserve_from(&self.streams, &self.transport.shared, len) => Some(reservation),
            else => None,
        }
    }

    /// Takes a whole frame from what the connection may hold of a pool, then
    /// from the pool, so a connection waits for no more of it than that.
    async fn reserve_from(
        connection: &Arc<ByteBudget>,
        pool: &Arc<ByteBudget>,
        len: usize,
    ) -> Option<InboundReservation> {
        let connection = connection.reserve(len).await?;
        Some(InboundReservation {
            _transport: pool.reserve(len).await?,
            _connection: Some(connection),
        })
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

    pub(super) fn received(event: TransportEvent<QuicConnId>, reservation: InboundReservation) -> Self {
        Self {
            event,
            _reservation: Some(reservation),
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

/// When a rate-limited warning was last logged. The tasks that share one
/// clone the `Arc`.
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
            "inbound queue saturated, dropping datagram"
        );
    }
}

/// Datagram path: reserve nonblocking, then enqueue. Datagram loss is an
/// expected overload response.
pub(super) fn try_send_received(
    tx: &FlumeSender<QueuedInboundEvent>,
    budget: &ConnectionInboundBudget,
    conn_id: QuicConnId,
    last_warn: &LastWarn,
    ev: TransportEvent<QuicConnId>,
) -> bool {
    let payload_bytes = match &ev {
        TransportEvent::Received { bytes, .. } => bytes.len(),
        _ => 0,
    };
    let Some(reservation) = budget.try_reserve(payload_bytes) else {
        warn_inbound_overflow(last_warn, conn_id, "byte budget exhausted");
        return true;
    };
    match tx.try_send(QueuedInboundEvent::received(ev, reservation)) {
        Ok(()) => true,
        Err(TrySendError::Disconnected(_)) => false,
        Err(TrySendError::Full(_)) => {
            warn_inbound_overflow(last_warn, conn_id, "event count limit reached");
            true
        }
    }
}

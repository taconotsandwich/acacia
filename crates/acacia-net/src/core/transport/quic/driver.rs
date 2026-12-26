use tokio::io::{AsyncRead, AsyncReadExt};

use super::*;

impl Drop for QuicTransport {
    fn drop(&mut self) {
        let deadline = Instant::now() + CONNECTION_DRIVER_SHUTDOWN_TIMEOUT;
        // Close admission and every Quinn connection first. This is the
        // global fence for accept/auth/publication races; per-driver signals
        // below preserve graceful local-close work for handles already known
        // to the engine.
        self.endpoint.close(0u32.into(), b"transport dropped");

        // Detach the engine-facing receiver before waiting so final lifecycle
        // publication cannot consume the grace window behind a stalled queue.
        // Accepted senders already queued are retained for completion; a
        // publication racing this detach fails and is covered by endpoint
        // close plus wait_idle.
        let replacement_rx = flume::bounded::<QueuedInboundEvent>(1).1;
        let inbound_rx = std::mem::replace(&mut self.inbound_rx, replacement_rx);
        let senders = std::mem::take(&mut self.senders);
        for sender in senders.into_values() {
            self.retire_sender(sender);
        }
        while let Ok(queued) = inbound_rx.try_recv() {
            if let Some(accepted) = queued.accepted {
                self.retire_sender(accepted.sender);
            }
        }
        drop(inbound_rx);
        self.authenticated_clients.clear();

        // All drivers run concurrently; this is one aggregate deadline, not
        // one timeout per connection. Keep the endpoint driver and owned
        // runtime alive until close frames have had a chance to execute.
        self.wait_for_retiring_drivers(deadline);
        if let Some(runtime) = self.runtime.take() {
            let endpoint = self.endpoint.clone();
            let (idle_tx, idle_rx) = mpsc::channel();
            runtime.spawn(async move {
                endpoint.wait_idle().await;
                let _ = idle_tx.send(());
            });
            let remaining = deadline.saturating_duration_since(Instant::now());
            if idle_rx.recv_timeout(remaining).is_err() {
                tracing::warn!("QUIC endpoint exceeded the shared shutdown deadline");
            }
            shutdown_runtime_until(runtime, deadline);
        }
    }
}

impl Transport for QuicTransport {
    type ConnectionId = QuicConnId;

    fn poll(&mut self, ctx: &mut TransportContext<Self::ConnectionId>) {
        // The readers that wait for room refill the queue as it empties: the
        // bound ends the poll however fast the peers send.
        for _ in 0..INBOUND_QUEUE_CAPACITY {
            let Ok(queued) = self.inbound_rx.try_recv() else {
                break;
            };
            let QueuedInboundEvent {
                event: ev,
                _reservation,
                accepted,
            } = queued;
            if let Some(accepted) = accepted {
                let TransportEvent::Connected { conn, .. } = &ev else {
                    unreachable!("accepted connection metadata requires a Connected event");
                };
                self.senders.insert(*conn, accepted.sender);
                self.authenticated_clients.insert(*conn, accepted.client_data);
            }
            if let TransportEvent::Disconnected { conn, .. } = &ev {
                self.retire_connection(*conn);
            }
            ctx.push(ev);
            drop(_reservation);
        }
        self.reap_retiring_drivers();
    }

    fn send(&mut self, conn: Self::ConnectionId, channel: ChannelKind, payload: Bytes) -> Result<(), TransportError> {
        if payload.len() > MAX_FRAME_BYTES {
            return Err(TransportError::Backend(format!(
                "QUIC payload {} bytes exceeds MAX_FRAME_BYTES ({MAX_FRAME_BYTES})",
                payload.len()
            )));
        }
        let sender = self
            .senders
            .get(&conn)
            .ok_or_else(|| TransportError::UnknownConnection(format!("quic conn {conn} not found")))?;
        if !sender.authenticated.load(Ordering::Acquire) {
            return Err(TransportError::Backend(
                "connection authentication is still pending".into(),
            ));
        }
        let reservation = sender
            .byte_budget
            .try_reserve(payload.len())
            .ok_or(TransportError::Backpressure)?;
        sender
            .commands
            .try_send(SendCmd {
                channel,
                payload,
                _reservation: reservation,
            })
            .map_err(|e| match e {
                flume::TrySendError::Full(_) => TransportError::Backpressure,
                flume::TrySendError::Disconnected(_) => TransportError::Closed,
            })
    }

    fn disconnect(&mut self, conn: Self::ConnectionId) {
        self.authenticated_clients.remove(&conn);
        // Retiring the handle flips its out-of-band cancellation signal and
        // retains only a completion latch; this never waits for space in the
        // command queue or for the driver itself.
        self.retire_connection(conn);
        self.reap_retiring_drivers();
    }

    fn connect(&mut self, addr: SocketAddr) -> Result<Self::ConnectionId, TransportError> {
        self.do_connect(addr)
    }
}

// ---------------------------------------------------------------------------
// Per-connection driver
// ---------------------------------------------------------------------------

pub(super) async fn drive_connection(
    conn_id: QuicConnId,
    conn: quinn::Connection,
    cmd_rx: Receiver<SendCmd>,
    inbound_tx: FlumeSender<QueuedInboundEvent>,
    inbound_byte_budget: Arc<InboundBudget>,
    shutdown: watch::Sender<bool>,
) {
    // When this connection last warned that a datagram was dropped.
    let last_warn: LastWarn = Arc::new(Mutex::new(None));

    let reader_conn = conn.clone();
    let reader_tx = inbound_tx.clone();
    let budget = inbound_byte_budget.connection();
    let body_progress = ConnectionBodyProgress::new(budget.stream_byte_limit());
    let reader_budget = budget.clone();
    let reader_shutdown = shutdown.clone();
    let streams = StreamReaders {
        conn_id,
        connection: conn.clone(),
        out: inbound_tx.clone(),
        budget,
        body_progress,
    };
    let reader_handle = tokio::spawn(async move {
        let mut stream_readers = JoinSet::new();
        let mut shutdown_rx = reader_shutdown.subscribe();
        loop {
            tokio::select! {
                biased;
                _ = wait_for_shutdown(&mut shutdown_rx) => break,
                accept = reader_conn.accept_bi() => {
                    match accept {
                        Ok((_send, recv)) => {
                            let stream_shutdown = reader_shutdown.subscribe();
                            stream_readers.spawn(read_stream(streams.clone(), recv, ChannelKind::ReliableOrdered, stream_shutdown));
                        }
                        Err(_) => break,
                    }
                }
                accept_uni = reader_conn.accept_uni() => {
                    match accept_uni {
                        Ok(recv) => {
                            let stream_shutdown = reader_shutdown.subscribe();
                            stream_readers.spawn(read_stream(streams.clone(), recv, ChannelKind::ReliableUnordered, stream_shutdown));
                        }
                        Err(_) => break,
                    }
                }
                dg = reader_conn.read_datagram() => {
                    match dg {
                        Ok(bytes) => {
                            // Drop the datagram (and emit a
                            // rate-limited warn) on inbound overflow
                            // rather than blocking the tokio task.
                            if !try_send_received(
                                &reader_tx,
                                &reader_budget,
                                conn_id,
                                &last_warn,
                                TransportEvent::Received {
                                    conn: conn_id,
                                    channel: ChannelKind::Unreliable,
                                    bytes,
                                },
                            ) {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
            }
        }
        stream_readers.abort_all();
        while stream_readers.join_next().await.is_some() {}
    });

    // Writer task: per-channel lazy stream open. Bi-directional reliable
    // stream is opened on first ReliableOrdered send; uni-streams are
    // per-send.
    let writer_conn = conn.clone();
    let mut writer_shutdown = shutdown.subscribe();
    let writer_handle = tokio::spawn(async move {
        let mut bi_send: Option<quinn::SendStream> = None;
        loop {
            let cmd = tokio::select! {
                biased;
                _ = wait_for_shutdown(&mut writer_shutdown) => break,
                result = cmd_rx.recv_async() => match result {
                    Ok(command) => command,
                    Err(_) => break,
                }
            };
            let SendCmd {
                channel,
                payload,
                _reservation,
            } = cmd;
            match channel {
                ChannelKind::ReliableOrdered => {
                    if bi_send.is_none() {
                        match writer_conn.open_bi().await {
                            Ok((send, _recv)) => {
                                bi_send = Some(send);
                            }
                            Err(e) => {
                                tracing::warn!("open_bi failed: {e}");
                                continue;
                            }
                        }
                    }
                    if let Some(s) = bi_send.as_mut()
                        && let Err(e) = write_framed(s, &payload).await
                    {
                        tracing::warn!("bi write failed: {e}");
                        bi_send = None;
                    }
                }
                ChannelKind::ReliableUnordered => match writer_conn.open_uni().await {
                    Ok(mut s) => match write_framed(&mut s, &payload).await {
                        Err(e) => {
                            tracing::warn!("uni write failed: {e}");
                        }
                        _ => {
                            let _ = s.finish();
                        }
                    },
                    Err(e) => tracing::warn!("open_uni failed: {e}"),
                },
                ChannelKind::Unreliable => {
                    if let Err(e) = writer_conn.send_datagram(payload) {
                        tracing::warn!("datagram send failed: {e}");
                    }
                }
            }
        }
    });

    // Cancellation is independent of the bounded command queue, so a full
    // or flow-control-stalled writer cannot delay local disconnect.
    let mut shutdown_rx = shutdown.subscribe();
    let close_err = tokio::select! {
        biased;
        _ = wait_for_shutdown(&mut shutdown_rx) => {
            conn.close(0u32.into(), b"local close");
            conn.closed().await
        }
        close_err = conn.closed() => close_err,
    };
    shutdown.send_replace(true);
    reader_handle.abort();
    writer_handle.abort();
    let _ = reader_handle.await;
    let _ = writer_handle.await;

    let reason = match close_err {
        quinn::ConnectionError::LocallyClosed => DisconnectReason::LocalClose,
        quinn::ConnectionError::ApplicationClosed(ref ac) => {
            // Server's `auth.authorize -> Reject(RejectReason)` path on the
            // accept side closes with code 1 and the reason bytes as the
            // close frame payload. We surface that as
            // `DisconnectReason::AuthRejected(reason)` so the client can
            // tell the user *why* (e.g. "invalid session token").
            //
            // For other application-close codes we keep the original
            // `RemoteClose` semantic (no message available).
            let code: u64 = ac.error_code.into_inner();
            if code == 1 {
                // Cap the reject reason at 256 bytes. A hostile
                // peer can pack up to ~1200 bytes (QUIC v1 close-frame
                // ceiling) into this field; truncating shrinks the
                // log-injection / UI-spoofing surface.
                let reason_str = truncate_reason(&ac.reason);
                DisconnectReason::AuthRejected(reason_str)
            } else {
                DisconnectReason::RemoteClose
            }
        }
        other => DisconnectReason::Lost(format!("{other}")),
    };
    // Bounded channel; use send_async so a backlogged engine
    // cannot block the tokio worker on the final Disconnected event.
    let _ = inbound_tx
        .send_async(QueuedInboundEvent::lifecycle(TransportEvent::Disconnected {
            conn: conn_id,
            reason,
        }))
        .await;
}

/// Authenticated frame-body bytes read across one connection, so concurrent
/// stream frames that share its link do not each require the whole minimum
/// link rate on their own, while a stalled stream still expires once a
/// connection budget's worth of other stream bytes has arrived.
#[derive(Clone)]
pub(super) struct ConnectionBodyProgress {
    received: Arc<AtomicU64>,
    max_shared_credit: usize,
}

impl ConnectionBodyProgress {
    pub(super) fn new(max_shared_credit: usize) -> Self {
        Self {
            received: Arc::new(AtomicU64::new(0)),
            max_shared_credit,
        }
    }

    fn snapshot(&self) -> u64 {
        self.received.load(Ordering::Relaxed)
    }

    fn record(&self, bytes: usize) {
        self.received.fetch_add(bytes as u64, Ordering::Relaxed);
    }

    fn credited_bytes(&self, start: u64, own_received: usize) -> usize {
        let connection_since_start = self.snapshot().saturating_sub(start);
        let other_received = connection_since_start
            .saturating_sub(own_received as u64)
            .min(self.max_shared_credit as u64) as usize;
        own_received.saturating_add(other_received)
    }
}

/// What the stream readers of one connection share.
#[derive(Clone)]
struct StreamReaders {
    conn_id: QuicConnId,
    connection: quinn::Connection,
    out: FlumeSender<QueuedInboundEvent>,
    budget: ConnectionInboundBudget,
    body_progress: ConnectionBodyProgress,
}

async fn read_stream(
    streams: StreamReaders,
    mut recv: quinn::RecvStream,
    channel: ChannelKind,
    mut shutdown: watch::Receiver<bool>,
) {
    let conn_id = streams.conn_id;
    // Frames inside a stream are length-prefixed: u32 BE length then payload.
    // We enforce `MAX_FRAME_BYTES` as a per-frame ceiling: an attacker (or
    // any peer after handshake) framing a header that declares more than the
    // cap causes us to drop the stream before allocating the declared body.
    // Once the length is validated, reserve the frame's bytes before
    // allocating or reading the body; waiting here propagates QUIC stream
    // flow control to the peer. The body is then held to
    // `frame_body_deadline` across the connection's active stream bodies,
    // so a stalled stream can hold its reservation only while sibling
    // stream progress within the connection's capped credit lasts.
    loop {
        let mut length_prefix = [0u8; 4];
        match recv.read_exact(&mut length_prefix).await {
            Ok(()) => {}
            Err(quinn::ReadExactError::FinishedEarly(0)) => break,
            Err(error) => {
                tracing::trace!("frame length read error: {error}");
                break;
            }
        }
        let len = u32::from_be_bytes(length_prefix) as usize;
        if len > MAX_FRAME_BYTES {
            tracing::warn!(
                target: "acacia_net",
                "quic stream frame {} bytes exceeds MAX_FRAME_BYTES ({}); closing stream",
                len,
                MAX_FRAME_BYTES
            );
            let _ = recv.stop(2u32.into());
            return;
        }

        let reservation = tokio::select! {
            biased;
            _ = wait_for_shutdown(&mut shutdown) => return,
            reservation = streams.budget.reserve(len) => match reservation {
                Some(reservation) => reservation,
                None => return,
            }
        };
        let mut payload = vec![0u8; len];
        match read_frame_body(&mut recv, &mut payload, &streams.body_progress).await {
            Ok(()) => {}
            Err(FrameBodyError::Read(error)) => {
                tracing::trace!("frame body read error: {error}");
                return;
            }
            Err(FrameBodyError::Late) => {
                tracing::warn!(
                    target: "acacia_net",
                    conn = conn_id,
                    bytes = len,
                    "quic stream frame body missed its deadline; closing connection"
                );
                streams
                    .connection
                    .close(FRAME_DEADLINE_CLOSE_CODE.into(), FRAME_DEADLINE_REASON);
                return;
            }
        }
        // A full queue holds the frame, and with it the stream, until `poll`
        // makes room: a reliable frame is never dropped.
        let received = TransportEvent::Received {
            conn: conn_id,
            channel,
            bytes: Bytes::from(payload),
        };
        let queued = tokio::select! {
            biased;
            _ = wait_for_shutdown(&mut shutdown) => return,
            queued = streams.out.send_async(QueuedInboundEvent::received(received, reservation)) => queued,
        };
        if queued.is_err() {
            return;
        }
    }
}

/// Why a stream frame's body did not arrive whole.
#[derive(Debug)]
pub(super) enum FrameBodyError {
    /// The peer fell behind `frame_body_deadline`.
    Late,
    /// The stream ended or failed first.
    Read(std::io::Error),
}

/// Reads a stream frame's body into `payload`. The peer is held to
/// `frame_body_deadline` at every byte across the connection's active stream
/// bodies, capped to one connection stream budget of bytes on sibling streams,
/// so concurrent streams sharing one slow link do not starve each other while
/// a stream that stalls gives its reservation up without indefinite deferral.
/// Each read is polled before its deadline, so bytes that were already there
/// when a busy runtime gave the reader its turn late are never counted as
/// late.
pub(super) async fn read_frame_body(
    recv: &mut (impl AsyncRead + Unpin),
    payload: &mut [u8],
    progress: &ConnectionBodyProgress,
) -> Result<(), FrameBodyError> {
    let reserved_at = tokio::time::Instant::now();
    let start = progress.snapshot();
    let mut received = 0;
    while received < payload.len() {
        let due = reserved_at + frame_body_deadline(progress.credited_bytes(start, received));
        match tokio::time::timeout_at(due, recv.read(&mut payload[received..])).await {
            Ok(Ok(0)) => return Err(FrameBodyError::Read(std::io::ErrorKind::UnexpectedEof.into())),
            Ok(Ok(read)) => {
                received += read;
                progress.record(read);
            }
            Ok(Err(error)) => return Err(FrameBodyError::Read(error)),
            Err(_) => {
                let updated_due = reserved_at + frame_body_deadline(progress.credited_bytes(start, received));
                if updated_due <= due {
                    return Err(FrameBodyError::Late);
                }
            }
        }
    }
    Ok(())
}

/// Time, from the reservation of a stream frame's bytes, by which a peer that
/// has sent `received` bytes of the body must have sent more.
pub(super) fn frame_body_deadline(received: usize) -> Duration {
    let link_millis = received as u64 * 1000 / FRAME_BODY_MIN_BYTES_PER_SECOND as u64;
    FRAME_BODY_DEADLINE_BASE + Duration::from_millis(link_millis)
}

/// Truncate a peer-supplied reason string to a safe upper bound.
///
/// QUIC v1 CONNECTION_CLOSE frames cap the reason at ~1200 bytes, but the
/// engine forwards the bytes unmodified into UI and logs. We cap at 256
/// bytes (the longest practical user-visible reason string) and append
/// the U+2026 "…" character on overflow. Non-UTF8 input falls back to a
/// fixed placeholder so log-injection has no surface.
pub(crate) fn truncate_reason(bytes: &[u8]) -> String {
    let s = match std::str::from_utf8(bytes) {
        Ok(s) => s,
        Err(_) => return "<non-utf8 reject reason>".to_string(),
    };
    if s.len() <= MAX_REJECT_REASON_BYTES {
        return s.to_string();
    }
    // Find the largest char boundary <= MAX_REJECT_REASON_BYTES so we
    // never split a multibyte scalar.
    let mut cut = MAX_REJECT_REASON_BYTES;
    while cut > 0 && !s.is_char_boundary(cut) {
        cut -= 1;
    }
    let mut out = String::with_capacity(cut + 3);
    out.push_str(&s[..cut]);
    out.push('\u{2026}'); // "…"
    out
}

async fn write_framed(send: &mut quinn::SendStream, payload: &[u8]) -> Result<(), quinn::WriteError> {
    let length_prefix = (payload.len() as u32).to_be_bytes();
    send.write_all(&length_prefix).await?;
    send.write_all(payload).await
}

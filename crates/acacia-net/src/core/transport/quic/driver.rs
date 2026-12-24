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
        // Drain inbound events.
        while let Ok(queued) = self.inbound_rx.try_recv() {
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
    inbound_byte_budget: Arc<ByteBudget>,
    shutdown: watch::Sender<bool>,
) {
    // Shared per-connection last-warned timestamp. All stream
    // readers and the datagram path clone this `Arc` so overflow warnings
    // against this connection share one rate-limit window.
    let last_warn: LastWarn = Arc::new(Mutex::new(None));

    let reader_conn = conn.clone();
    let reader_tx = inbound_tx.clone();
    let reader_last_warn = last_warn.clone();
    let reader_byte_budget = inbound_byte_budget.clone();
    let reader_shutdown = shutdown.clone();
    let streams = StreamReaders {
        conn_id,
        connection: conn.clone(),
        out: inbound_tx.clone(),
        connection_budget: ByteBudget::new(INBOUND_BYTE_BUDGET_PER_CONNECTION),
        transport_budget: inbound_byte_budget.clone(),
        last_warn: last_warn.clone(),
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
                                &reader_byte_budget,
                                conn_id,
                                &reader_last_warn,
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

/// What the stream readers of one connection share.
#[derive(Clone)]
struct StreamReaders {
    conn_id: QuicConnId,
    connection: quinn::Connection,
    out: FlumeSender<QueuedInboundEvent>,
    connection_budget: Arc<ByteBudget>,
    transport_budget: Arc<ByteBudget>,
    last_warn: LastWarn,
}

impl StreamReaders {
    /// Takes a whole frame from the connection's budget, then from the
    /// transport's. A connection's frames hold or wait for no more of the
    /// shared budget than its own, and since every reservation is whole,
    /// frames that wait on each other cannot deadlock.
    async fn reserve(&self, len: usize) -> Option<InboundReservation> {
        let connection = self.connection_budget.reserve(len).await?;
        let transport = self.transport_budget.reserve(len).await?;
        Some(InboundReservation::stream(connection, transport))
    }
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
    // Once the length is validated, reserve from the connection's and the
    // transport's byte budgets before allocating or reading the body; waiting
    // here propagates QUIC stream flow control to the peer. The body is then
    // held to `frame_body_deadline` as it arrives, so a peer cannot hold its
    // reservation by stalling or by sending slowly.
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
            reservation = streams.reserve(len) => match reservation {
                Some(reservation) => reservation,
                None => return,
            }
        };
        let mut payload = vec![0u8; len];
        match read_frame_body(&mut recv, &mut payload).await {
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
        if !try_send_received_reserved(
            &streams.out,
            conn_id,
            &streams.last_warn,
            TransportEvent::Received {
                conn: conn_id,
                channel,
                bytes: Bytes::from(payload),
            },
            reservation,
        ) {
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
/// `frame_body_deadline` at every byte, not only at the last: its next bytes
/// are due by the deadline of those that have arrived, so a peer that stalls
/// gives its reservation up without the wait a whole frame is allowed. Each
/// read is polled before its deadline, so bytes that were already there when
/// a busy runtime gave the reader its turn late are never counted as late.
pub(super) async fn read_frame_body(
    recv: &mut (impl AsyncRead + Unpin),
    payload: &mut [u8],
) -> Result<(), FrameBodyError> {
    let reserved_at = tokio::time::Instant::now();
    let mut received = 0;
    while received < payload.len() {
        let due = reserved_at + frame_body_deadline(received);
        match tokio::time::timeout_at(due, recv.read(&mut payload[received..])).await {
            Ok(Ok(0)) => return Err(FrameBodyError::Read(std::io::ErrorKind::UnexpectedEof.into())),
            Ok(Ok(read)) => received += read,
            Ok(Err(error)) => return Err(FrameBodyError::Read(error)),
            Err(_) => return Err(FrameBodyError::Late),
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

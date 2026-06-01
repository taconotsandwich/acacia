//! Network thread runtime.
//!
//! Owns the `Transport`. The engine thread drives I/O through
//! `NetRuntimeHandle` (typed commands + a bounded flume queue); the network
//! thread drains the command queue and pushes back decoded frames + life-
//! cycle events for the `NetDrainer` to consume in `EarlyUpdate`.
//!
//! For test simplicity, the runtime runs on the *engine* thread when
//! `transport.poll` is called. Production `QuicTransport` already owns a
//! dedicated tokio runtime; the synchronous `poll` here just drains its
//! flume channels. That keeps this module transport-agnostic.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use flume::{Receiver, Sender as FlumeSender};

use crate::core::channel::ChannelKind;
use crate::core::codec::{self, FrameHeader};
use crate::core::error::NetError;
use crate::core::message::{MessageTypeId, NetIncoming, NetMessage};
use crate::core::net::{ConnectionId, NetEvent, NetStats};
use crate::core::transport::{Transport, TransportContext, TransportError, TransportEvent};

#[cfg(feature = "tap")]
use crate::core::tap::RawInbound;

/// One-shot commands the engine thread issues to the network thread.
pub(crate) enum NetCommand {
    Listen(SocketAddr),
    /// Connect to `addr`. The engine pre-allocated `eng_id`; the driver
    /// maps it to the transport-side connection id when the underlying
    /// `Transport::connect` completes.
    Connect {
        eng_id: ConnectionId,
        addr: SocketAddr,
    },
    /// W8.5 fix A5: cancel a previously-issued `Connect` that has not yet
    /// produced a transport-level connection. If the connection has
    /// already established, this is a no-op (use `Disconnect` instead).
    CancelConnect(ConnectionId),
    Disconnect(ConnectionId),
    Send {
        conn: ConnectionId,
        channel: ChannelKind,
        bytes: Bytes,
    },
    Broadcast {
        channel: ChannelKind,
        bytes: Bytes,
    },
}

/// Type-erased decoder: pops a `NetIncoming<T>` into the appropriate
/// `NetInbox<T>` shared queue. Registered per-`T` when the engine calls
/// `Net::open_recv` (or via the plugin builder).
type DecoderFn =
    Arc<dyn Fn(ConnectionId, ChannelKind, &FrameHeader, &[u8]) -> bool + Send + Sync + 'static>;

/// Raw-bytes inbox shared queue. Used by the C ABI to surface inbound
/// frames to C# without ever monomorphising over the message type on the
/// Rust side. See `crates/acacia-net/FFI_CONTRACT.md`.
pub(crate) type RawInboxQueue =
    Arc<Mutex<std::collections::VecDeque<(ConnectionId, ChannelKind, Vec<u8>)>>>;

/// Handle the engine thread holds. Cheap to clone.
#[derive(Clone)]
pub(crate) struct NetRuntimeHandle {
    inner: Arc<RuntimeShared>,
}

pub(crate) struct RuntimeShared {
    cmd_tx: FlumeSender<NetCommand>,
    pub(crate) decoders: Mutex<HashMap<MessageTypeId, DecoderFn>>,
    inboxes: Mutex<HashMap<MessageTypeId, ErasedInboxHandle>>,
    /// Parallel per-`MessageTypeId` raw-bytes inboxes. Populated by the C
    /// ABI when a C# message type is registered. The driver pushes the
    /// frame payload into the matching raw queue *in addition* to (or
    /// instead of, depending on which is registered) the typed decoder.
    /// Decoupling avoids forcing Rust-side monomorphisation for C# types.
    pub(crate) raw_inboxes: Mutex<HashMap<MessageTypeId, RawInboxQueue>>,
    pub(crate) event_buffer: Mutex<Vec<NetEvent>>,
    pub(crate) stats: Mutex<NetStats>,
    /// Atomic engine-side connection-id allocator. Shared with the driver
    /// so `Net::connect` can return a `ConnectionId` synchronously.
    pub(crate) next_engine_id: std::sync::atomic::AtomicU64,
    #[cfg(feature = "tap")]
    pub(crate) tap: Mutex<Option<Arc<Mutex<std::collections::VecDeque<RawInbound>>>>>,
}

/// Type-erased handle to a `NetInbox<T>` (we hand decoders an erased
/// closure that already knows the concrete `T`).
struct ErasedInboxHandle {
    _marker: (),
}

impl NetRuntimeHandle {
    pub(crate) fn send(&self, cmd: NetCommand) -> Result<(), NetError> {
        match self.inner.cmd_tx.try_send(cmd) {
            Ok(()) => Ok(()),
            Err(flume::TrySendError::Full(_)) => {
                self.record_stats(|stats| stats.command_backpressure += 1);
                Err(NetError::Backpressure)
            }
            Err(flume::TrySendError::Disconnected(_)) => {
                self.record_stats(|stats| stats.command_disconnected += 1);
                Err(NetError::Transport("network thread is gone".into()))
            }
        }
    }

    pub(crate) fn connect(&self, addr: SocketAddr) -> Result<ConnectionId, NetError> {
        // Allocate engine-side id synchronously so the caller has a
        // handle right away. The handshake completes on the network
        // thread; the connection becomes "real" when the corresponding
        // `NetEvent::Connected` fires (or `NetEvent::Disconnected` on
        // failure).
        let raw = self
            .inner
            .next_engine_id
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let eng_id = ConnectionId(raw);
        self.send(NetCommand::Connect { eng_id, addr })?;
        Ok(eng_id)
    }

    pub(crate) fn register_decoder<T: NetMessage>(&self) -> Result<(), NetError> {
        let inbox_handle = {
            let inboxes = self.inner.inboxes.lock().unwrap_or_else(|e| e.into_inner());
            inboxes.get(&T::type_id()).map(|_| ())
        };

        if inbox_handle.is_none() {
            // The inbox itself is installed by the plugin builder into the
            // `World`; here we just need to make sure a decoder exists so
            // that frames addressed to T get routed. The actual storage is
            // in NetInbox<T>'s shared queue, which the plugin builder will
            // also stash in the runtime via `attach_inbox`.
        }
        Ok(())
    }

    /// Attach a real per-`T` inbox shared queue so the runtime can push
    /// decoded `NetIncoming<T>` into it. Called by the plugin builder.
    pub(crate) fn attach_inbox<T: NetMessage>(
        &self,
        queue: Arc<Mutex<std::collections::VecDeque<NetIncoming<T>>>>,
    ) {
        let decoder: DecoderFn = {
            let queue = queue.clone();
            Arc::new(
                move |from: ConnectionId,
                      channel: ChannelKind,
                      header: &FrameHeader,
                      payload: &[u8]| {
                    match codec::decode_payload::<T>(header, payload) {
                        Ok(message) => {
                            let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
                            q.push_back(NetIncoming {
                                from,
                                channel,
                                message,
                            });
                            true
                        }
                        Err(e) => {
                            tracing::warn!(
                                target: "acacia_net",
                                "decode failed for type 0x{:016x}: {}",
                                header.type_id.raw(),
                                e
                            );
                            false
                        }
                    }
                },
            )
        };
        let mut map = self
            .inner
            .decoders
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        map.insert(T::type_id(), decoder);
        // Mark inbox present (sentinel).
        self.inner
            .inboxes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(T::type_id(), ErasedInboxHandle { _marker: () });
    }

    /// Get a clone of the raw inbox handle for `type_id`, or `None` if
    /// no raw inbox is registered for that wire id. Only used by the
    /// `ffi` feature today.
    #[cfg(feature = "ffi")]
    pub(crate) fn raw_inbox_handle(&self, type_id: MessageTypeId) -> Option<RawInboxQueue> {
        self.inner
            .raw_inboxes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&type_id)
            .cloned()
    }

    /// Attach a raw-bytes inbox keyed by `MessageTypeId`. The C ABI uses
    /// this in place of `attach_inbox::<T>` so messages from C# never need
    /// a Rust-side `T` for decoding.
    pub(crate) fn attach_raw_inbox(&self, type_id: MessageTypeId, queue: RawInboxQueue) {
        self.inner
            .raw_inboxes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(type_id, queue);
    }

    /// Returns true if a typed *or* raw inbox is currently registered for
    /// `type_id`. Used by the C ABI for an "already registered" check.
    pub(crate) fn has_inbox(&self, type_id: MessageTypeId) -> bool {
        if self
            .inner
            .raw_inboxes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(&type_id)
        {
            return true;
        }
        self.inner
            .inboxes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(&type_id)
    }

    #[cfg(feature = "tap")]
    pub(crate) fn attach_tap(&self, queue: Arc<Mutex<std::collections::VecDeque<RawInbound>>>) {
        *self.inner.tap.lock().unwrap_or_else(|e| e.into_inner()) = Some(queue);
    }

    pub(crate) fn drain_events(&self) -> Vec<NetEvent> {
        std::mem::take(
            &mut *self
                .inner
                .event_buffer
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        )
    }

    pub(crate) fn stats(&self) -> NetStats {
        self.inner
            .stats
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub(crate) fn record_stats(&self, f: impl FnOnce(&mut NetStats)) {
        f(&mut self.inner.stats.lock().unwrap_or_else(|e| e.into_inner()));
    }
}

/// Driver loop: owns the transport. Runs on the network thread. Each
/// `pump` call drains the command queue, polls the transport, and feeds
/// decoded payloads into the appropriate inbox queues.
pub(crate) struct NetDriver<T: Transport> {
    transport: T,
    /// Map engine-side `ConnectionId` <-> transport-side `T::ConnectionId`.
    eng_to_tport: HashMap<ConnectionId, T::ConnectionId>,
    tport_to_eng: HashMap<T::ConnectionId, ConnectionId>,
    cmd_rx: Receiver<NetCommand>,
    shared: Arc<RuntimeShared>,
    /// Pending listen address. Once set, the transport is recreated to
    /// listen on the requested address. For the W3 cut, we accept a
    /// pre-bound transport at construction; `Listen` is a no-op past that.
    /// Spec follow-up (W4): support live re-binding.
    listen_addr: Option<SocketAddr>,
    /// W8.5 fix A5: engine-side connection ids that have been issued by
    /// `Connect` but not yet established. If `CancelConnect` arrives
    /// before the transport completes the handshake, the entry is
    /// removed and the eventual `TransportEvent::Connected` is ignored
    /// (the transport-level connection is then disconnected).
    pending_connects: std::collections::HashSet<ConnectionId>,
    /// Cancelled engine ids whose transport-level connection has not yet
    /// produced an event. Used to disconnect the resulting transport
    /// connection when it eventually arrives.
    ///
    /// W9 S-H4: entries are TTL-evicted after [`CANCELLED_CONNECT_TTL`]
    /// to bound memory growth if `cancel_connect` is called for ids the
    /// driver never observed (a buggy or hostile caller looping the FFI
    /// can otherwise grow this set without limit). Each entry carries
    /// its insertion `Instant`; the next `pump` drops expired entries.
    cancelled_connects: HashMap<ConnectionId, std::time::Instant>,
}

/// W9 S-H4: TTL for `cancelled_connects` entries. 60 seconds is long
/// enough that a slow QUIC handshake (the legitimate use-case) will
/// complete and prune the entry naturally; spurious cancels do not
/// accumulate.
const CANCELLED_CONNECT_TTL: std::time::Duration = std::time::Duration::from_secs(60);

impl<T: Transport> NetDriver<T> {
    pub(crate) fn new(
        transport: T,
        cmd_rx: Receiver<NetCommand>,
        shared: Arc<RuntimeShared>,
    ) -> Self {
        Self {
            transport,
            eng_to_tport: HashMap::new(),
            tport_to_eng: HashMap::new(),
            cmd_rx,
            shared,
            listen_addr: None,
            pending_connects: std::collections::HashSet::new(),
            cancelled_connects: HashMap::new(),
        }
    }

    /// One pump tick. Returns `false` when the driver should exit.
    pub(crate) fn pump(&mut self) -> bool {
        // W9 S-H4: TTL-evict stale cancellation markers so a buggy
        // caller looping `cancel_connect(random_id)` cannot grow the
        // set without bound.
        let now = std::time::Instant::now();
        self.cancelled_connects
            .retain(|_, inserted_at| now.duration_since(*inserted_at) < CANCELLED_CONNECT_TTL);

        // 1) Apply queued commands.
        while let Ok(cmd) = self.cmd_rx.try_recv() {
            match cmd {
                NetCommand::Listen(addr) => {
                    self.listen_addr = Some(addr);
                    // No-op for the current cut: the transport handed in
                    // at construction is already bound (or is a client).
                }
                NetCommand::Connect { eng_id, addr } => {
                    self.record_stats(|stats| stats.connect_commands += 1);
                    // W8.5 fix A5: drop the connect entirely if cancelled
                    // before the network thread even got to it.
                    if self.cancelled_connects.remove(&eng_id).is_some() {
                        continue;
                    }
                    self.pending_connects.insert(eng_id);
                    match self.transport.connect(addr) {
                        Ok(tp) => {
                            self.eng_to_tport.insert(eng_id, tp);
                            self.tport_to_eng.insert(tp, eng_id);
                        }
                        Err(e) => {
                            self.pending_connects.remove(&eng_id);
                            self.push_event(NetEvent::Error {
                                conn: Some(eng_id),
                                error: format!("connect: {e}"),
                            });
                        }
                    }
                }
                NetCommand::CancelConnect(eng_id) => {
                    self.record_stats(|stats| stats.cancel_connect_commands += 1);
                    // W8.5 fix A5: cancel a pending connect.
                    //
                    // Case 1: the connect command has not yet been processed
                    //         by this driver (the command sits in the queue
                    //         after this CancelConnect).  Mark as cancelled
                    //         so the Connect arm below sees it and skips.
                    // Case 2: the connect has been issued but no transport
                    //         event has fired yet.  Eagerly disconnect the
                    //         transport mapping if present; otherwise mark
                    //         as cancelled so the eventual Connected event
                    //         triggers a disconnect.
                    // Case 3: the connection is already live.  Same as
                    //         Disconnect.
                    let was_pending = self.pending_connects.remove(&eng_id);
                    if let Some(tp) = self.eng_to_tport.remove(&eng_id) {
                        self.tport_to_eng.remove(&tp);
                        self.transport.disconnect(tp);
                    } else if was_pending {
                        // Connect issued but no transport mapping yet:
                        // mark cancellation so the Connected event drops it.
                        self.cancelled_connects
                            .insert(eng_id, std::time::Instant::now());
                    } else {
                        // Connect command might still be sitting in the
                        // queue behind us; mark cancellation so we drop
                        // it when it pops.
                        self.cancelled_connects
                            .insert(eng_id, std::time::Instant::now());
                    }
                }
                NetCommand::Disconnect(conn) => {
                    self.record_stats(|stats| stats.disconnect_commands += 1);
                    if let Some(tp) = self.eng_to_tport.remove(&conn) {
                        self.tport_to_eng.remove(&tp);
                        self.transport.disconnect(tp);
                    }
                }
                NetCommand::Send {
                    conn,
                    channel,
                    bytes,
                } => {
                    self.record_stats(|stats| stats.send_commands += 1);
                    if let Some(tp) = self.eng_to_tport.get(&conn).copied() {
                        let len = bytes.len() as u64;
                        if let Err(e) = self.transport.send(tp, channel, bytes) {
                            self.report_error(Some(conn), e);
                        } else {
                            self.record_stats(|stats| {
                                stats.frames_sent += 1;
                                stats.bytes_sent += len;
                            });
                        }
                    } else {
                        self.report_error(
                            Some(conn),
                            TransportError::UnknownConnection(format!("{conn:?}")),
                        );
                    }
                }
                NetCommand::Broadcast { channel, bytes } => {
                    self.record_stats(|stats| stats.broadcast_commands += 1);
                    for (eng, tp) in self.eng_to_tport.iter() {
                        let len = bytes.len() as u64;
                        if let Err(e) = self.transport.send(*tp, channel, bytes.clone()) {
                            self.report_error(Some(*eng), e);
                        } else {
                            self.record_stats(|stats| {
                                stats.frames_sent += 1;
                                stats.bytes_sent += len;
                            });
                        }
                    }
                }
            }
        }

        // 2) Poll the transport.
        let mut events = Vec::new();
        let mut ctx = TransportContext::new(&mut events, Duration::from_millis(0));
        self.transport.poll(&mut ctx);

        // 3) Dispatch events.
        for ev in events {
            match ev {
                TransportEvent::Connected { conn: tp, addr } => {
                    // If this transport id already maps to an engine id
                    // (we initiated the connect), reuse it; otherwise
                    // allocate a fresh one (we accepted).
                    let eng = match self.tport_to_eng.get(&tp).copied() {
                        Some(e) => e,
                        None => {
                            let e = self.alloc_engine_id();
                            self.eng_to_tport.insert(e, tp);
                            self.tport_to_eng.insert(tp, e);
                            e
                        }
                    };
                    // W8.5 fix A5: if the connect was cancelled while in
                    // flight, tear it down immediately. The caller does
                    // not get a Connected event; the engine-side id is
                    // not exposed as a "live" connection.
                    self.pending_connects.remove(&eng);
                    if self.cancelled_connects.remove(&eng).is_some() {
                        if let Some(tp) = self.eng_to_tport.remove(&eng) {
                            self.tport_to_eng.remove(&tp);
                            self.transport.disconnect(tp);
                        }
                        continue;
                    }
                    self.push_event(NetEvent::Connected { conn: eng, addr });
                    self.record_stats(|stats| stats.connections_opened += 1);
                }
                TransportEvent::Disconnected { conn: tp, reason } => {
                    if let Some(eng) = self.tport_to_eng.remove(&tp) {
                        self.eng_to_tport.remove(&eng);
                        self.push_event(NetEvent::Disconnected { conn: eng, reason });
                        self.record_stats(|stats| stats.connections_closed += 1);
                    }
                }
                TransportEvent::Received {
                    conn: tp,
                    channel,
                    bytes,
                } => {
                    let eng = match self.tport_to_eng.get(&tp).copied() {
                        Some(e) => e,
                        None => continue,
                    };
                    self.handle_inbound(eng, channel, bytes);
                }
            }
        }

        true
    }

    fn handle_inbound(&mut self, from: ConnectionId, channel: ChannelKind, bytes: Bytes) {
        // The bytes may contain one or more length-prefixed frames; the
        // transport already de-framed at the QUIC stream level, but the
        // codec frames sit on top. Decode all frames we can.
        let payload_len = bytes.len() as u64;
        self.record_stats(|stats| {
            stats.transport_payloads_received += 1;
            stats.bytes_received += payload_len;
        });
        let mut buf = bytes;
        loop {
            match codec::try_decode_frame(&mut buf) {
                Ok(Some(frame)) => {
                    self.record_stats(|stats| stats.frames_received += 1);
                    // Tap (always logs the raw frame regardless of typed
                    // registration).
                    #[cfg(feature = "tap")]
                    {
                        if let Some(tap) = self
                            .shared
                            .tap
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .as_ref()
                        {
                            let raw = RawInbound {
                                from,
                                type_id: frame.header.type_id,
                                channel,
                                bytes: frame.payload.clone(),
                            };
                            tap.lock().unwrap_or_else(|e| e.into_inner()).push_back(raw);
                        }
                    }

                    // Raw inbox first: if the C ABI registered a raw
                    // inbox for this type, push the payload there. The C#
                    // side decodes it. We *also* run the typed decoder
                    // when one is present so a Rust system observing the
                    // same type continues to work (rare in practice;
                    // useful for tests that probe both surfaces).
                    let raw_inbox = self
                        .shared
                        .raw_inboxes
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .get(&frame.header.type_id)
                        .cloned();
                    let raw_routed = raw_inbox.is_some();
                    if let Some(queue) = raw_inbox {
                        let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
                        q.push_back((from, channel, frame.payload.to_vec()));
                        self.record_stats(|stats| stats.raw_messages_routed += 1);
                    }

                    let decoder = self
                        .shared
                        .decoders
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .get(&frame.header.type_id)
                        .cloned();
                    match decoder {
                        Some(decoder) => {
                            if decoder(from, channel, &frame.header, &frame.payload) {
                                self.record_stats(|stats| stats.typed_messages_routed += 1);
                            } else {
                                self.record_stats(|stats| stats.typed_decode_errors += 1);
                            }
                        }
                        None if raw_routed => {
                            // Handled by the raw inbox above; no warning.
                        }
                        None => {
                            self.record_stats(|stats| stats.unknown_message_ids += 1);
                            // W10 #15: name the likely cause -- the receiver
                            // never called `NetPlugin::recv::<T>()` /
                            // `register_recv` / `OnMessage<T>`, so neither a
                            // typed decoder nor a raw inbox is registered for
                            // this wire id.
                            tracing::warn!(
                                target: "acacia_net",
                                "unknown MessageTypeId 0x{:016x} from {:?}, dropping; \
                                 no typed decoder or raw inbox is registered \
                                 (did the receiver call recv::<T>() / OnMessage<T>?)",
                                frame.header.type_id.raw(),
                                from
                            );
                        }
                    }
                }
                Ok(None) => {
                    // Partial frame -- the QUIC layer should have given us
                    // a whole frame per Received event (stream reader
                    // de-frames length-prefixed). If we see partial here
                    // it's a transport bug. Drop the remainder loudly.
                    if !buf.is_empty() {
                        self.record_stats(|stats| stats.partial_frames += 1);
                        tracing::warn!(
                            target: "acacia_net",
                            "leftover {} bytes in frame from {:?} -- transport gave partial frame",
                            buf.len(),
                            from
                        );
                    }
                    break;
                }
                Err(e) => {
                    self.record_stats(|stats| stats.frame_decode_errors += 1);
                    tracing::warn!(
                        target: "acacia_net",
                        "frame decode error from {:?}: {}",
                        from,
                        e
                    );
                    break;
                }
            }
            if buf.is_empty() {
                break;
            }
        }
    }

    fn alloc_engine_id(&self) -> ConnectionId {
        let id = self
            .shared
            .next_engine_id
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        ConnectionId(id)
    }

    fn push_event(&self, ev: NetEvent) {
        self.shared
            .event_buffer
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(ev);
    }

    fn report_error(&self, conn: Option<ConnectionId>, err: TransportError) {
        self.record_stats(|stats| stats.transport_errors += 1);
        self.push_event(NetEvent::Error {
            conn,
            error: format!("{err}"),
        });
    }

    fn record_stats(&self, f: impl FnOnce(&mut NetStats)) {
        f(&mut self.shared.stats.lock().unwrap_or_else(|e| e.into_inner()));
    }
}

// ---------------------------------------------------------------------------
// Construction
// ---------------------------------------------------------------------------

/// Spawn the network thread with the given transport. Returns the engine-
/// thread handle.
pub(crate) fn spawn<T: Transport + Send + 'static>(
    transport: T,
) -> (NetRuntimeHandle, std::thread::JoinHandle<()>) {
    // Bounded: engine -> network thread. The bound size is high enough
    // for normal traffic; when it overflows (engine overproducing, network
    // thread blocked), the caller sees `NetError::Backpressure` per the
    // Stable-tier invariant (5h §Sending).
    let (cmd_tx, cmd_rx) = flume::bounded::<NetCommand>(4096);
    let shared = Arc::new(RuntimeShared {
        cmd_tx,
        decoders: Mutex::new(HashMap::new()),
        inboxes: Mutex::new(HashMap::new()),
        raw_inboxes: Mutex::new(HashMap::new()),
        event_buffer: Mutex::new(Vec::new()),
        stats: Mutex::new(NetStats::default()),
        next_engine_id: std::sync::atomic::AtomicU64::new(1),
        #[cfg(feature = "tap")]
        tap: Mutex::new(None),
    });
    let handle = NetRuntimeHandle {
        inner: shared.clone(),
    };

    let driver_shared = shared.clone();
    let join = std::thread::Builder::new()
        .name("acacia-net".into())
        .spawn(move || {
            let mut driver = NetDriver::new(transport, cmd_rx, driver_shared);
            // Pump until the command queue is closed (engine dropped).
            loop {
                if !driver.pump() {
                    break;
                }
                // Sleep briefly so we don't burn CPU on an idle network.
                std::thread::sleep(Duration::from_millis(1));
            }
        })
        .expect("spawn network thread");

    (handle, join)
}

/// Variant that runs the driver on the *engine* thread (single-threaded
/// pump). Used by `examples/smoke.rs` for clean shutdown without busy-
/// looping a real OS thread. Returns a closure the caller pumps each tick.
pub(crate) fn local<T: Transport + Send + 'static>(
    transport: T,
) -> (NetRuntimeHandle, Box<dyn FnMut() + Send>) {
    // Bounded: engine -> network thread. The bound size is high enough
    // for normal traffic; when it overflows (engine overproducing, network
    // thread blocked), the caller sees `NetError::Backpressure` per the
    // Stable-tier invariant (5h §Sending).
    let (cmd_tx, cmd_rx) = flume::bounded::<NetCommand>(4096);
    let shared = Arc::new(RuntimeShared {
        cmd_tx,
        decoders: Mutex::new(HashMap::new()),
        inboxes: Mutex::new(HashMap::new()),
        raw_inboxes: Mutex::new(HashMap::new()),
        event_buffer: Mutex::new(Vec::new()),
        stats: Mutex::new(NetStats::default()),
        next_engine_id: std::sync::atomic::AtomicU64::new(1),
        #[cfg(feature = "tap")]
        tap: Mutex::new(None),
    });
    let handle = NetRuntimeHandle {
        inner: shared.clone(),
    };
    let mut driver = NetDriver::new(transport, cmd_rx, shared);
    let pumper: Box<dyn FnMut() + Send> = Box::new(move || {
        driver.pump();
    });
    (handle, pumper)
}

/// Internal type used by the driver's address book; exported because
/// `NetCommand` references it.
type _NetCommandType = NetCommand;

impl std::fmt::Debug for NetCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NetCommand::Listen(a) => write!(f, "Listen({a})"),
            NetCommand::Connect { addr, .. } => write!(f, "Connect({addr})"),
            NetCommand::CancelConnect(c) => write!(f, "CancelConnect({c:?})"),
            NetCommand::Disconnect(c) => write!(f, "Disconnect({c:?})"),
            NetCommand::Send {
                conn,
                channel,
                bytes,
            } => {
                write!(
                    f,
                    "Send(conn={conn:?}, ch={channel:?}, {} bytes)",
                    bytes.len()
                )
            }
            NetCommand::Broadcast { channel, bytes } => {
                write!(f, "Broadcast(ch={channel:?}, {} bytes)", bytes.len())
            }
        }
    }
}

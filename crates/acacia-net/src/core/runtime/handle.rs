use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use flume::Sender as FlumeSender;

use crate::core::auth::ClientData;
use crate::core::channel::ChannelKind;
use crate::core::codec::{self, FrameHeader};
use crate::core::error::NetError;
#[cfg(feature = "ffi")]
use crate::core::message::MessageTypeId;
use crate::core::message::{NetIncoming, NetMessage};
use crate::core::net::{
    ConnectionId, NetEvent, NetStats, SessionGeneration, SessionRole, SessionState, SessionStatus,
};
use crate::core::transport::TransportChoice;

#[cfg(feature = "tap")]
use crate::core::tap::RawInbound;

use super::budgets::{
    reconcile_typed_wire_budget, record_typed_inbox_drops, release_bytes,
    sync_all_typed_inbox_budgets, try_reserve_bytes, TypedWireBudget, COMMAND_QUEUE_BYTE_CAPACITY,
    INBOX_QUEUE_CAPACITY, TYPED_INBOX_BYTE_CAPACITY, TYPED_INBOX_GLOBAL_BYTE_CAPACITY,
};
use super::helpers::reset_session_event_queues;
use super::{DecodeOutcome, DecoderFn, ErasedInboxHandle, NetCommand, NetRuntimeHandle};
#[cfg(feature = "ffi")]
use super::{RawInboxBuffer, RawInboxQueue};

impl NetRuntimeHandle {
    pub(crate) fn send(&self, cmd: NetCommand) -> Result<(), NetError> {
        if self.inner.shutdown_requested.load(Ordering::Acquire) {
            self.record_stats(|stats| stats.command_disconnected += 1);
            return Err(NetError::Transport("network thread is gone".into()));
        }
        let queued_bytes = cmd.queued_bytes();
        if !try_reserve_bytes(
            &self.inner.command_bytes,
            queued_bytes,
            COMMAND_QUEUE_BYTE_CAPACITY,
        ) {
            self.record_stats(|stats| {
                stats.command_backpressure += 1;
                stats.command_byte_backpressure += 1;
            });
            return Err(NetError::Backpressure);
        }
        if self.inner.shutdown_requested.load(Ordering::Acquire) {
            release_bytes(&self.inner.command_bytes, queued_bytes);
            self.record_stats(|stats| stats.command_disconnected += 1);
            return Err(NetError::Transport("network thread is gone".into()));
        }
        match self.inner.cmd_tx.try_send(cmd) {
            Ok(()) => {
                if self.inner.shutdown_requested.load(Ordering::Acquire) {
                    self.record_stats(|stats| stats.command_disconnected += 1);
                    Err(NetError::Transport("network thread is gone".into()))
                } else {
                    Ok(())
                }
            }
            Err(flume::TrySendError::Full(_)) => {
                release_bytes(&self.inner.command_bytes, queued_bytes);
                self.record_stats(|stats| stats.command_backpressure += 1);
                Err(NetError::Backpressure)
            }
            Err(flume::TrySendError::Disconnected(_)) => {
                release_bytes(&self.inner.command_bytes, queued_bytes);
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

    pub(crate) fn start_with_transport(
        &self,
        role: SessionRole,
        addr: SocketAddr,
        transport: Option<TransportChoice>,
    ) -> Result<Option<ConnectionId>, NetError> {
        self.start_with_transport_inner(role, addr, transport, None)
    }

    /// Schedule a start and return a one-shot receipt used by authority FFI
    /// calls to confirm the local endpoint bind. The receipt is deliberately
    /// unavailable to client dialing, whose handshake remains asynchronous.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn start_with_transport_ack(
        &self,
        role: SessionRole,
        addr: SocketAddr,
        transport: Option<TransportChoice>,
    ) -> Result<flume::Receiver<Result<(), String>>, NetError> {
        let (acknowledgement, receipt) = flume::bounded(1);
        self.start_with_transport_inner(role, addr, transport, Some(acknowledgement))?;
        Ok(receipt)
    }

    fn start_with_transport_inner(
        &self,
        role: SessionRole,
        addr: SocketAddr,
        transport: Option<TransportChoice>,
        acknowledgement: Option<FlumeSender<Result<(), String>>>,
    ) -> Result<Option<ConnectionId>, NetError> {
        if role == SessionRole::Offline {
            return Err(NetError::Transport(
                "cannot start a session with the offline role".into(),
            ));
        }

        let (generation, client_conn, previous) = {
            let mut status = self.inner.session.lock().unwrap_or_else(|e| e.into_inner());
            if status.state != SessionState::Stopped {
                return Err(NetError::Transport(format!(
                    "cannot start {role:?} while session is {:?}",
                    status.state
                )));
            }
            reset_session_event_queues(&self.inner);
            self.inner
                .authoritative_client_id
                .store(0, Ordering::Release);
            let previous = *status;
            let next = status.generation.0.wrapping_add(1).max(1);
            let generation = SessionGeneration(next);
            let client_conn = (role == SessionRole::Client).then(|| {
                let raw = self
                    .inner
                    .next_engine_id
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                ConnectionId(raw)
            });
            *status = SessionStatus {
                role,
                state: SessionState::Starting,
                generation,
            };
            (generation, client_conn, previous)
        };

        if let Err(error) = self.send(NetCommand::Start {
            generation,
            role,
            addr,
            client_conn,
            transport: transport.map(Box::new),
            acknowledgement,
        }) {
            let mut status = self.inner.session.lock().unwrap_or_else(|e| e.into_inner());
            if status.generation == generation && status.state == SessionState::Starting {
                *status = previous;
            }
            return Err(error);
        }

        Ok(client_conn)
    }

    pub(crate) fn stop(&self) -> Result<(), NetError> {
        let (generation, previous) = {
            let mut status = self.inner.session.lock().unwrap_or_else(|e| e.into_inner());
            match status.state {
                SessionState::Stopped | SessionState::Stopping => return Ok(()),
                _ => {}
            }
            let previous = *status;
            status.state = SessionState::Stopping;
            (status.generation, previous)
        };
        if let Err(error) = self.send(NetCommand::Stop(generation)) {
            let mut status = self.inner.session.lock().unwrap_or_else(|e| e.into_inner());
            if status.generation == generation && status.state == SessionState::Stopping {
                *status = previous;
            }
            return Err(error);
        }
        Ok(())
    }

    pub(crate) fn status(&self) -> SessionStatus {
        *self.inner.session.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn authoritative_client_id(&self) -> Option<ConnectionId> {
        let raw = self.inner.authoritative_client_id.load(Ordering::Acquire);
        (raw != 0).then_some(ConnectionId(raw))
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
        let wire_budget = Arc::new(Mutex::new(TypedWireBudget::default()));
        let sync_budget: Arc<dyn Fn() + Send + Sync + 'static> = {
            let queue = queue.clone();
            let wire_budget = wire_budget.clone();
            let global_bytes = self.inner.typed_inbox_bytes.clone();
            Arc::new(move || {
                let queue = queue.lock().unwrap_or_else(|e| e.into_inner());
                let mut budget = wire_budget.lock().unwrap_or_else(|e| e.into_inner());
                reconcile_typed_wire_budget(queue.len(), &mut budget, &global_bytes);
            })
        };
        let decoder: DecoderFn = {
            let queue = queue.clone();
            let wire_budget = wire_budget.clone();
            let shared = self.inner.clone();
            Arc::new(
                move |from: ConnectionId,
                      channel: ChannelKind,
                      header: &FrameHeader,
                      payload: &[u8]| {
                    let payload_len = payload.len();
                    if payload_len > TYPED_INBOX_BYTE_CAPACITY {
                        record_typed_inbox_drops(&shared, 1, payload_len as u64);
                        return DecodeOutcome::Dropped;
                    }
                    let (mut dropped_messages, mut dropped_bytes) = (0u64, 0u64);
                    {
                        let mut queue = queue.lock().unwrap_or_else(|e| e.into_inner());
                        let mut budget = wire_budget.lock().unwrap_or_else(|e| e.into_inner());
                        reconcile_typed_wire_budget(
                            queue.len(),
                            &mut budget,
                            &shared.typed_inbox_bytes,
                        );
                        while queue.len() >= INBOX_QUEUE_CAPACITY
                            || budget.bytes.saturating_add(payload_len) > TYPED_INBOX_BYTE_CAPACITY
                        {
                            let Some(_dropped) = queue.pop_front() else {
                                break;
                            };
                            let encoded_bytes = budget
                                .sizes
                                .pop_front()
                                .expect("typed inbox wire ledger drift");
                            budget.bytes -= encoded_bytes;
                            release_bytes(&shared.typed_inbox_bytes, encoded_bytes);
                            dropped_messages += 1;
                            dropped_bytes += encoded_bytes as u64;
                        }
                    }
                    record_typed_inbox_drops(&shared, dropped_messages, dropped_bytes);

                    let mut reserved = try_reserve_bytes(
                        &shared.typed_inbox_bytes,
                        payload_len,
                        TYPED_INBOX_GLOBAL_BYTE_CAPACITY,
                    );
                    if !reserved {
                        sync_all_typed_inbox_budgets(&shared);
                        reserved = try_reserve_bytes(
                            &shared.typed_inbox_bytes,
                            payload_len,
                            TYPED_INBOX_GLOBAL_BYTE_CAPACITY,
                        );
                    }
                    if !reserved {
                        record_typed_inbox_drops(&shared, 1, payload_len as u64);
                        return DecodeOutcome::Dropped;
                    }

                    let message = match codec::decode_payload::<T>(header, payload) {
                        Ok(message) => message,
                        Err(e) => {
                            release_bytes(&shared.typed_inbox_bytes, payload_len);
                            tracing::warn!(
                                target: "acacia_net",
                                "decode failed for type 0x{:016x}: {}",
                                header.type_id.raw(),
                                e
                            );
                            return DecodeOutcome::DecodeError;
                        }
                    };

                    let mut queue = queue.lock().unwrap_or_else(|e| e.into_inner());
                    let mut budget = wire_budget.lock().unwrap_or_else(|e| e.into_inner());
                    reconcile_typed_wire_budget(
                        queue.len(),
                        &mut budget,
                        &shared.typed_inbox_bytes,
                    );
                    queue.push_back(NetIncoming {
                        from,
                        channel,
                        message,
                    });
                    budget.sizes.push_back(payload_len);
                    budget.bytes += payload_len;
                    DecodeOutcome::Routed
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
            .insert(T::type_id(), ErasedInboxHandle { sync_budget });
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

    #[cfg(feature = "ffi")]
    pub(crate) fn new_raw_inbox(&self) -> RawInboxQueue {
        Arc::new(Mutex::new(RawInboxBuffer::new(
            self.inner.raw_inbox_budget.clone(),
        )))
    }

    /// Attach a raw-bytes inbox keyed by `MessageTypeId`. The C ABI uses
    /// this in place of `attach_inbox::<T>` so messages from C# never need
    /// a Rust-side `T` for decoding.
    #[cfg(feature = "ffi")]
    pub(crate) fn attach_raw_inbox(&self, type_id: MessageTypeId, queue: RawInboxQueue) {
        self.inner
            .raw_inboxes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(type_id, queue);
    }

    /// Returns true if a typed *or* raw inbox is currently registered for
    /// `type_id`. Used by the C ABI for an "already registered" check.
    #[cfg(feature = "ffi")]
    pub(crate) fn has_inbox(&self, type_id: MessageTypeId) -> bool {
        #[cfg(feature = "ffi")]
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
        *self
            .inner
            .tap_budget
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = TypedWireBudget::default();
    }

    pub(crate) fn drain_events(&self) -> Vec<NetEvent> {
        self.inner
            .event_buffer
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
            .collect()
    }

    /// Destructively drain at most `capacity` C-ABI lifecycle events. Events
    /// beyond the requested capacity remain queued for the next call.
    #[cfg(feature = "ffi")]
    pub(crate) fn drain_ffi_events(&self, capacity: usize) -> Vec<NetEvent> {
        let mut events = self
            .inner
            .ffi_event_buffer
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let count = capacity.min(events.len());
        events.drain(..count).collect()
    }

    #[cfg(feature = "ffi")]
    pub(crate) fn event_drop_counts(&self) -> (u64, u64) {
        (
            self.engine_events_dropped(),
            self.inner.ffi_events_dropped.load(Ordering::Relaxed),
        )
    }

    pub(crate) fn engine_events_dropped(&self) -> u64 {
        self.inner.engine_events_dropped.load(Ordering::Relaxed)
    }

    pub(crate) fn authenticated_identity(&self, conn: ConnectionId) -> Option<ClientData> {
        self.inner
            .authenticated_clients
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .get(&conn)
            .cloned()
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

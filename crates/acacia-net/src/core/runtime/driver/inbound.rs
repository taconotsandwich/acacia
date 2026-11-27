use std::sync::atomic::Ordering;

use bytes::Bytes;

use crate::core::channel::ChannelKind;
use crate::core::codec;
use crate::core::error::DisconnectReason;
use crate::core::net::{ConnectionId, NetEvent, NetStats, SessionRole, SessionState};
#[cfg(feature = "tap")]
use crate::core::tap::RawInbound;
use crate::core::transport::TransportError;

#[cfg(feature = "tap")]
use super::super::helpers::push_bounded_tap;
use super::super::helpers::{bound_event_detail, push_bounded_event, truncate_utf8};
use super::super::{DecodeOutcome, NetDriver};

impl NetDriver {
    pub(super) fn handle_inbound(
        &mut self,
        from: ConnectionId,
        channel: ChannelKind,
        bytes: Bytes,
    ) {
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
                    match codec::decode_internal_control(&frame.header, &frame.payload) {
                        Ok(Some(control)) => {
                            if let Err(error) = self.apply_internal_control(from, channel, control)
                            {
                                self.disconnect_protocol_violation(from, error);
                                return;
                            }
                            continue;
                        }
                        Ok(None) => {}
                        Err(error) => {
                            self.disconnect_protocol_violation(
                                from,
                                format!("invalid internal control frame: {error}"),
                            );
                            return;
                        }
                    }
                    if self
                        .pending_client_connected
                        .as_ref()
                        .is_some_and(|(pending, _)| *pending == from)
                    {
                        self.disconnect_protocol_violation(
                            from,
                            "gameplay frame arrived before authoritative identity assignment"
                                .into(),
                        );
                        return;
                    }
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
                            let (messages_dropped, bytes_dropped) =
                                push_bounded_tap(&self.shared, tap, raw);
                            if messages_dropped > 0 {
                                self.record_stats(|stats| {
                                    stats.tap_messages_dropped += messages_dropped;
                                    stats.tap_bytes_dropped += bytes_dropped;
                                });
                            }
                        }
                    }

                    // Raw inbox first: if the C ABI registered a raw
                    // inbox for this type, push the payload there. The C#
                    // side decodes it. We *also* run the typed decoder
                    // when one is present so a Rust system observing the
                    // same type continues to work (rare in practice;
                    // useful for tests that probe both surfaces).
                    #[cfg(any(feature = "script-bridge", feature = "script-replication"))]
                    let raw_inbox = self
                        .shared
                        .raw_inboxes
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .get(&frame.header.type_id)
                        .cloned();
                    #[cfg(any(feature = "script-bridge", feature = "script-replication"))]
                    let raw_routed = raw_inbox.is_some();
                    #[cfg(not(any(feature = "script-bridge", feature = "script-replication")))]
                    let raw_routed = false;
                    #[cfg(any(feature = "script-bridge", feature = "script-replication"))]
                    if let Some(queue) = raw_inbox {
                        let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
                        let outcome = q.push(from, channel, &frame.payload);
                        let overflowed = q.lossless && outcome.messages_dropped != 0;
                        drop(q);
                        self.record_stats(|stats| {
                            if outcome.stored {
                                stats.raw_messages_routed += 1;
                            }
                            stats.raw_inbox_messages_dropped += outcome.messages_dropped;
                            stats.raw_inbox_bytes_dropped += outcome.bytes_dropped;
                        });
                        if overflowed {
                            self.disconnect_protocol_violation(
                                from,
                                "reliable protocol inbox overflow".into(),
                            );
                            return;
                        }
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
                            match decoder(from, channel, &frame.header, &frame.payload) {
                                DecodeOutcome::Routed => {
                                    self.record_stats(|stats| stats.typed_messages_routed += 1);
                                }
                                DecodeOutcome::DecodeError => {
                                    self.record_stats(|stats| stats.typed_decode_errors += 1);
                                }
                                DecodeOutcome::Dropped => {}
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

    pub(super) fn apply_internal_control(
        &mut self,
        from: ConnectionId,
        transport_channel: ChannelKind,
        control: codec::InternalControlFrame,
    ) -> Result<(), String> {
        if transport_channel != ChannelKind::ReliableOrdered {
            return Err("identity assignment arrived on a non-reliable channel".into());
        }
        let status = self.session_status();
        if status.role != SessionRole::Client || self.client_authority_conn != Some(from) {
            return Err("identity assignment came from a non-authority connection".into());
        }
        let codec::InternalControlFrame::AssignClientId(authoritative_id) = control;
        match self.shared.authoritative_client_id.compare_exchange(
            0,
            authoritative_id,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => {
                if let Some((conn, addr)) = self.pending_client_connected.take() {
                    if conn != from {
                        return Err(
                            "identity assignment did not match the pending authority".into()
                        );
                    }
                    self.push_event(NetEvent::Connected { conn, addr });
                    self.record_stats(|stats| stats.connections_opened += 1);
                    self.set_session_state(
                        status.generation,
                        SessionRole::Client,
                        SessionState::Running,
                    );
                }
                Ok(())
            }
            Err(existing) if existing == authoritative_id => Ok(()),
            Err(existing) => Err(format!(
                "authority changed the assigned client identity from {existing} to {authoritative_id}"
            )),
        }
    }

    pub(super) fn disconnect_protocol_violation(&mut self, from: ConnectionId, mut detail: String) {
        truncate_utf8(&mut detail, crate::core::net::NET_EVENT_DETAIL_CAPACITY);
        self.record_stats(|stats| {
            stats.frame_decode_errors += 1;
            stats.transport_errors += 1;
        });
        self.push_event(NetEvent::Error {
            conn: Some(from),
            error: detail.clone(),
        });

        let Some(transport_conn) = self.eng_to_tport.remove(&from) else {
            return;
        };
        self.tport_to_eng.remove(&transport_conn);
        self.shared
            .authenticated_clients
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .remove(&from);
        self.pending_connects.remove(&from);
        if self.client_authority_conn == Some(from) {
            self.client_authority_conn = None;
            self.pending_client_connected = None;
            self.shared
                .authoritative_client_id
                .store(0, Ordering::Release);
        }
        if let Some(transport) = self.transport.as_mut() {
            transport.disconnect(transport_conn);
        }
        self.push_event(NetEvent::Disconnected {
            conn: from,
            reason: DisconnectReason::Lost(detail),
        });
        self.record_stats(|stats| stats.connections_closed += 1);
    }

    pub(super) fn alloc_engine_id(&self) -> ConnectionId {
        let id = self
            .shared
            .next_engine_id
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        ConnectionId(id)
    }

    pub(super) fn push_event(&self, ev: NetEvent) {
        let ev = bound_event_detail(ev);
        #[cfg(feature = "script-bridge")]
        let engine_event = ev.clone();
        #[cfg(not(feature = "script-bridge"))]
        let engine_event = ev;
        let engine_dropped = push_bounded_event(
            &self.shared.event_buffer,
            crate::core::net::ENGINE_EVENT_QUEUE_CAPACITY,
            engine_event,
        );
        if engine_dropped {
            self.shared
                .engine_events_dropped
                .fetch_add(1, Ordering::Relaxed);
        }
        #[cfg(feature = "script-bridge")]
        {
            let ffi_dropped = push_bounded_event(
                &self.shared.ffi_event_buffer,
                crate::core::net::FFI_EVENT_QUEUE_CAPACITY,
                ev,
            );
            if ffi_dropped {
                self.shared
                    .ffi_events_dropped
                    .fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    pub(super) fn report_error(&self, conn: Option<ConnectionId>, err: TransportError) {
        self.record_stats(|stats| stats.transport_errors += 1);
        self.push_event(NetEvent::Error {
            conn,
            error: format!("{err}"),
        });
    }

    pub(super) fn record_stats(&self, f: impl FnOnce(&mut NetStats)) {
        f(&mut self.shared.stats.lock().unwrap_or_else(|e| e.into_inner()));
    }
}

use std::sync::atomic::Ordering;

use flume::Sender as FlumeSender;

use crate::core::channel::ChannelKind;
use crate::core::clock::Instant;
use crate::core::codec;
use crate::core::net::{ConnectionId, NetEvent, SessionGeneration, SessionRole, SessionState, SessionStatus};
use crate::core::transport::TransportError;
use crate::core::transport::endpoint::BoundListeners;

use super::super::helpers::truncate_utf8;
use super::super::{NetDriver, SessionRecord};

impl NetDriver {
    pub(super) fn send_client_identity_assignment(
        &mut self,
        now: Instant,
        transport_conn: u64,
        authoritative_id: ConnectionId,
    ) -> Result<(), TransportError> {
        let frame = codec::encode_assign_client_id(authoritative_id.0);
        self.transmit(now, transport_conn, ChannelKind::ReliableOrdered, frame)
    }

    pub(super) fn fail_start(
        &mut self,
        generation: SessionGeneration,
        conn: Option<ConnectionId>,
        mut error: String,
        acknowledgement: Option<FlumeSender<Result<(), String>>>,
    ) {
        truncate_utf8(&mut error, crate::core::net::NET_EVENT_DETAIL_CAPACITY);
        self.transport = None;
        self.link = None;
        self.active_generation = None;
        self.client_authority_conn = None;
        self.pending_client_connected = None;
        self.shared.authoritative_client_id.store(0, Ordering::Release);
        self.shared
            .authenticated_clients
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clear();
        self.eng_to_tport.clear();
        self.tport_to_eng.clear();
        self.pending_connects.clear();
        self.set_session_stopped_if(generation);
        self.record_stats(|stats| stats.transport_errors += 1);
        if let Some(acknowledgement) = acknowledgement {
            let _ = acknowledgement.try_send(Err(error.clone()));
        }
        self.push_event(NetEvent::Error { conn, error });
    }

    pub(super) fn stop_session(&mut self, generation: SessionGeneration) {
        if self.active_generation != Some(generation) {
            self.set_session_stopped_if(generation);
            return;
        }

        let connections: Vec<(ConnectionId, u64)> = self
            .eng_to_tport
            .iter()
            .map(|(engine, transport)| (*engine, *transport))
            .collect();
        if let Some(transport) = self.transport.as_mut() {
            for (_, conn) in &connections {
                transport.disconnect(*conn);
            }
        }
        self.transport = None;
        self.link = None;
        self.active_generation = None;
        self.client_authority_conn = None;
        self.pending_client_connected = None;
        self.shared.authoritative_client_id.store(0, Ordering::Release);
        self.shared
            .authenticated_clients
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clear();
        self.eng_to_tport.clear();
        self.tport_to_eng.clear();
        self.pending_connects.clear();
        self.cancelled_connects.clear();
        for (conn, _) in connections {
            self.push_event(NetEvent::Disconnected {
                conn,
                reason: crate::core::error::DisconnectReason::LocalClose,
            });
            self.record_stats(|stats| stats.connections_closed += 1);
        }
        self.set_session_stopped_if(generation);
    }

    pub(super) fn session_status(&self) -> SessionStatus {
        self.shared.session.lock().unwrap_or_else(|e| e.into_inner()).status
    }

    pub(super) fn set_session_state(&self, generation: SessionGeneration, role: SessionRole, state: SessionState) {
        let mut session = self.shared.session.lock().unwrap_or_else(|e| e.into_inner());
        let status = &mut session.status;
        if status.generation == generation {
            *status = SessionStatus {
                role,
                state,
                generation,
            };
        }
    }

    /// The one way into [`SessionState::Listening`], so that state never holds
    /// the endpoints of an earlier generation.
    pub(super) fn set_session_listening(
        &self,
        generation: SessionGeneration,
        role: SessionRole,
        bound: BoundListeners,
    ) {
        let mut session = self.shared.session.lock().unwrap_or_else(|e| e.into_inner());
        if session.status.generation == generation {
            *session = SessionRecord {
                status: SessionStatus {
                    role,
                    state: SessionState::Listening,
                    generation,
                },
                bound,
            };
        }
    }

    pub(super) fn set_session_stopped_if(&self, generation: SessionGeneration) {
        let mut session = self.shared.session.lock().unwrap_or_else(|e| e.into_inner());
        let status = &mut session.status;
        if status.generation == generation {
            *status = SessionStatus {
                role: SessionRole::Offline,
                state: SessionState::Stopped,
                generation,
            };
            self.shared.authoritative_client_id.store(0, Ordering::Release);
        }
    }

    pub(super) fn set_session_stopped(&self) {
        let mut session = self.shared.session.lock().unwrap_or_else(|e| e.into_inner());
        let status = &mut session.status;
        status.role = SessionRole::Offline;
        status.state = SessionState::Stopped;
        self.shared.authoritative_client_id.store(0, Ordering::Release);
    }
}

use std::sync::atomic::Ordering;
use std::time::Duration;

use crate::core::clock::Instant;
use crate::core::net::{ConnectionId, NetEvent, SessionRole, SessionState};
use crate::core::transport::{EndpointMode, TransportContext, TransportError, TransportEvent};

use super::super::budgets::release_bytes;
use super::super::{CANCELLED_CONNECT_TTL, NetCommand, NetDriver};

impl NetDriver {
    /// One pump tick. Returns `false` when the driver should exit.
    pub(crate) fn pump(&mut self) -> bool {
        if self.shared.shutdown_requested.load(Ordering::Acquire) {
            while let Ok(command) = self.cmd_rx.try_recv() {
                release_bytes(&self.shared.command_bytes, command.queued_bytes());
            }
            if let Some(generation) = self.active_generation {
                self.stop_session(generation);
            } else {
                self.set_session_stopped();
            }
            return false;
        }

        // W9 S-H4: TTL-evict stale cancellation markers so a buggy
        // caller looping `cancel_connect(random_id)` cannot grow the
        // set without bound.
        let now = Instant::now();
        self.cancelled_connects
            .retain(|_, inserted_at| now.duration_since(*inserted_at) < CANCELLED_CONNECT_TTL);

        // 1) Apply queued commands.
        while let Ok(cmd) = self.cmd_rx.try_recv() {
            release_bytes(&self.shared.command_bytes, cmd.queued_bytes());
            match cmd {
                NetCommand::Start {
                    generation,
                    role,
                    addr,
                    client_conn,
                    transport,
                    acknowledgement,
                } => {
                    self.client_authority_conn = None;
                    self.pending_client_connected = None;
                    self.shared
                        .authoritative_client_id
                        .store(0, Ordering::Release);
                    if self.transport.is_some() {
                        self.fail_start(
                            generation,
                            client_conn,
                            "a transport is already active".into(),
                            acknowledgement,
                        );
                        continue;
                    }
                    if let Some(transport) = transport {
                        self.factory.reconfigure(*transport);
                    }
                    let mode = match role {
                        SessionRole::Client => EndpointMode::Client,
                        SessionRole::Server | SessionRole::Host => EndpointMode::Server,
                        SessionRole::Offline => {
                            self.fail_start(
                                generation,
                                client_conn,
                                "offline is not a startable role".into(),
                                acknowledgement,
                            );
                            continue;
                        }
                    };
                    let mut transport = match self.factory.open(mode, addr) {
                        Ok(transport) => transport,
                        Err(error) => {
                            self.fail_start(
                                generation,
                                client_conn,
                                error.to_string(),
                                acknowledgement,
                            );
                            continue;
                        }
                    };
                    self.active_generation = Some(generation);
                    match role {
                        SessionRole::Client => {
                            let eng_id = client_conn.expect("client start has connection id");
                            self.client_authority_conn = Some(eng_id);
                            self.record_stats(|stats| stats.connect_commands += 1);
                            self.pending_connects.insert(eng_id);
                            match transport.connect(addr) {
                                Ok(tp) => {
                                    self.eng_to_tport.insert(eng_id, tp);
                                    self.tport_to_eng.insert(tp, eng_id);
                                    self.transport = Some(transport);
                                    self.set_session_state(
                                        generation,
                                        role,
                                        SessionState::Connecting,
                                    );
                                }
                                Err(error) => {
                                    self.pending_connects.remove(&eng_id);
                                    self.active_generation = None;
                                    self.fail_start(
                                        generation,
                                        Some(eng_id),
                                        format!("connect: {error}"),
                                        acknowledgement,
                                    );
                                }
                            }
                        }
                        SessionRole::Server | SessionRole::Host => {
                            self.transport = Some(transport);
                            self.set_session_state(generation, role, SessionState::Listening);
                            if let Some(acknowledgement) = acknowledgement {
                                let _ = acknowledgement.try_send(Ok(()));
                            }
                        }
                        SessionRole::Offline => unreachable!(),
                    }
                }
                NetCommand::Stop(generation) => {
                    self.stop_session(generation);
                }
                NetCommand::Connect { eng_id, addr } => {
                    self.record_stats(|stats| stats.connect_commands += 1);
                    // W8.5 fix A5: drop the connect entirely if cancelled
                    // before the network thread even got to it.
                    if self.cancelled_connects.remove(&eng_id).is_some() {
                        continue;
                    }
                    self.pending_connects.insert(eng_id);
                    let Some(transport) = self.transport.as_mut() else {
                        self.pending_connects.remove(&eng_id);
                        self.push_event(NetEvent::Error {
                            conn: Some(eng_id),
                            error: "connect: network session is stopped".into(),
                        });
                        continue;
                    };
                    match transport.connect(addr) {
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
                        if let Some(transport) = self.transport.as_mut() {
                            transport.disconnect(tp);
                        }
                    } else if was_pending {
                        // Connect issued but no transport mapping yet:
                        // mark cancellation so the Connected event drops it.
                        self.cancelled_connects.insert(eng_id, Instant::now());
                    } else {
                        // Connect command might still be sitting in the
                        // queue behind us; mark cancellation so we drop
                        // it when it pops.
                        self.cancelled_connects.insert(eng_id, Instant::now());
                    }
                }
                NetCommand::Disconnect(conn) => {
                    self.record_stats(|stats| stats.disconnect_commands += 1);
                    if let Some(tp) = self.eng_to_tport.get(&conn).copied() {
                        if let Some(transport) = self.transport.as_mut() {
                            transport.disconnect(tp);
                        }
                    }
                }
                NetCommand::Send {
                    conn,
                    channel,
                    bytes,
                } => {
                    self.record_stats(|stats| stats.send_commands += 1);
                    if self.client_authority_conn == Some(conn)
                        && self.shared.authoritative_client_id.load(Ordering::Acquire) == 0
                    {
                        self.report_error(
                            Some(conn),
                            TransportError::Other(
                                "connection is awaiting authoritative identity assignment".into(),
                            ),
                        );
                        continue;
                    }
                    if let Some(tp) = self.eng_to_tport.get(&conn).copied() {
                        let len = bytes.len() as u64;
                        match self.transport.as_mut() {
                            Some(transport) => match transport.send(tp, channel, bytes) {
                                Ok(()) => self.record_stats(|stats| {
                                    stats.frames_sent += 1;
                                    stats.bytes_sent += len;
                                }),
                                Err(error) => self.report_error(Some(conn), error),
                            },
                            None => self.report_error(Some(conn), TransportError::Closed),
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
                    let targets: Vec<(ConnectionId, u64)> = self
                        .eng_to_tport
                        .iter()
                        .filter(|(eng, _)| {
                            self.client_authority_conn != Some(**eng)
                                || self.shared.authoritative_client_id.load(Ordering::Acquire) != 0
                        })
                        .map(|(eng, tp)| (*eng, *tp))
                        .collect();
                    for (eng, tp) in targets {
                        let len = bytes.len() as u64;
                        match self.transport.as_mut() {
                            Some(transport) => match transport.send(tp, channel, bytes.clone()) {
                                Ok(()) => self.record_stats(|stats| {
                                    stats.frames_sent += 1;
                                    stats.bytes_sent += len;
                                }),
                                Err(error) => self.report_error(Some(eng), error),
                            },
                            None => self.report_error(Some(eng), TransportError::Closed),
                        }
                    }
                }
            }
        }

        // 2) Poll the transport.
        let mut events = Vec::new();
        if let Some(transport) = self.transport.as_mut() {
            let mut ctx = TransportContext::new(&mut events, Duration::from_millis(0));
            transport.poll(&mut ctx);
        }

        // 3) Dispatch events.
        for ev in events {
            match ev {
                TransportEvent::Connected { conn: tp, addr } => {
                    let client_data = self
                        .transport
                        .as_mut()
                        .and_then(|transport| transport.take_client_data(tp));
                    // If this transport id already maps to an engine id
                    // (we initiated the connect), reuse it; otherwise
                    // allocate a fresh one (we accepted).
                    let (eng, accepted) = match self.tport_to_eng.get(&tp).copied() {
                        Some(e) => (e, false),
                        None => {
                            let e = self.alloc_engine_id();
                            self.eng_to_tport.insert(e, tp);
                            self.tport_to_eng.insert(tp, e);
                            (e, true)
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
                            if let Some(transport) = self.transport.as_mut() {
                                transport.disconnect(tp);
                            }
                        }
                        continue;
                    }
                    let status = self.session_status();
                    if accepted && matches!(status.role, SessionRole::Server | SessionRole::Host) {
                        if let Err(error) = self.send_client_identity_assignment(tp, eng) {
                            self.eng_to_tport.remove(&eng);
                            self.tport_to_eng.remove(&tp);
                            if let Some(transport) = self.transport.as_mut() {
                                transport.disconnect(tp);
                            }
                            self.report_error(
                                Some(eng),
                                TransportError::Other(format!(
                                    "authoritative client identity handshake failed: {error}"
                                )),
                            );
                            continue;
                        }
                        if let Some(client_data) = client_data {
                            self.shared
                                .authenticated_clients
                                .lock()
                                .unwrap_or_else(|error| error.into_inner())
                                .insert(eng, client_data);
                        }
                    }
                    if status.role == SessionRole::Client && self.client_authority_conn == Some(eng)
                    {
                        self.pending_client_connected = Some((eng, addr));
                    } else {
                        self.push_event(NetEvent::Connected { conn: eng, addr });
                        self.record_stats(|stats| stats.connections_opened += 1);
                    }
                    if status.role == SessionRole::Client && self.client_authority_conn != Some(eng)
                    {
                        self.set_session_state(
                            status.generation,
                            SessionRole::Client,
                            SessionState::Running,
                        );
                    }
                }
                TransportEvent::Disconnected { conn: tp, reason } => {
                    if let Some(eng) = self.tport_to_eng.remove(&tp) {
                        self.eng_to_tport.remove(&eng);
                        self.shared
                            .authenticated_clients
                            .lock()
                            .unwrap_or_else(|error| error.into_inner())
                            .remove(&eng);
                        self.pending_connects.remove(&eng);
                        if self.client_authority_conn == Some(eng) {
                            self.client_authority_conn = None;
                            self.pending_client_connected = None;
                            self.shared
                                .authoritative_client_id
                                .store(0, Ordering::Release);
                        }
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

        let status = self.session_status();
        if status.role == SessionRole::Client
            && matches!(
                status.state,
                SessionState::Connecting | SessionState::Running
            )
            && self.eng_to_tport.is_empty()
            && self.pending_connects.is_empty()
        {
            self.transport = None;
            self.active_generation = None;
            self.client_authority_conn = None;
            self.pending_client_connected = None;
            self.shared
                .authoritative_client_id
                .store(0, Ordering::Release);
            self.shared
                .authenticated_clients
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .clear();
            self.set_session_stopped_if(status.generation);
        }

        true
    }
}

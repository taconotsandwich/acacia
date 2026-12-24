use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::core::auth::ClientData;
#[cfg(not(target_arch = "wasm32"))]
use crate::core::clock::Instant;
use crate::core::error::NetError;
use crate::core::join_ticket::JoinTicketIdentity;
use crate::core::link::LinkConditions;
use crate::core::runtime::{ConnectionRecord, NetCommand, NetRuntimeHandle, RuntimeOwner};
use crate::core::transport::TransportConfig;
#[cfg(any(feature = "quic", feature = "websocket"))]
use crate::core::transport::endpoint::BoundListeners;
use crate::core::transport::endpoint::NetworkEndpoint;

#[cfg(any(feature = "quic", feature = "websocket"))]
use super::SessionGeneration;
use super::{
    ConnectionId, NetSession, NetState, NetStats, SessionRole, SessionState, SessionStatus,
    managed_play_start_admission,
};

impl NetSession {
    pub(crate) fn new(runtime: NetRuntimeHandle, owner: Arc<RuntimeOwner>) -> Self {
        Self {
            state: Arc::new(Mutex::new(NetState::default())),
            runtime,
            owner,
            #[cfg(feature = "replication")]
            replication: None,
        }
    }

    fn started(&self) {
        #[cfg(feature = "replication")]
        if let Some(replication) = &self.replication {
            replication.started(self.status());
        }
    }

    /// Start a client endpoint and begin connecting to `addr`.
    pub fn start_client(&self, addr: SocketAddr) -> Result<ConnectionId, NetError> {
        let _admission = managed_play_start_admission()?;
        self.start_client_inner(addr, None)
    }

    /// Start a client atomically with a restartable transport configuration.
    /// This is the preferred QUIC path because TLS trust and server name are
    /// attached to the same start command as the destination address.
    pub fn start_client_with(&self, addr: SocketAddr, transport: TransportConfig) -> Result<ConnectionId, NetError> {
        let _admission = managed_play_start_admission()?;
        self.start_client_inner(addr, Some(transport))
    }

    /// Resolve the host of `options.endpoint` and start a client with the
    /// first address it has. Resolving a name blocks on the system resolver.
    #[cfg(feature = "quic")]
    pub fn start_client_with_options(
        &self,
        options: crate::core::transport::client::NetworkClientOptions,
    ) -> Result<ConnectionId, NetError> {
        self.start_client_with(
            options.peer_address()?,
            TransportConfig::quic_client_authenticated(options.quic_trust, options.credentials),
        )
    }

    fn start_client_inner(
        &self,
        addr: SocketAddr,
        transport: Option<TransportConfig>,
    ) -> Result<ConnectionId, NetError> {
        let conn = self
            .runtime
            .start_with_transport(SessionRole::Client, addr, transport.map(Into::into))?
            .ok_or_else(|| NetError::Transport("client start did not allocate a connection".into()))?;
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.connections.clear();
        state.pending_dials.clear();
        state.pending_dials.insert(addr, conn);
        drop(state);
        self.started();
        Ok(conn)
    }

    /// Start an authoritative dedicated-server endpoint bound to `addr`.
    pub fn start_server(&self, addr: SocketAddr) -> Result<(), NetError> {
        let _admission = managed_play_start_admission()?;
        self.start_server_inner(addr, None)
    }

    /// Start a dedicated server atomically with its restartable transport
    /// configuration. QUIC servers must use this or preconfigure
    /// [`crate::NetPlugin`] with an explicit identity.
    pub fn start_server_with(&self, addr: SocketAddr, transport: TransportConfig) -> Result<(), NetError> {
        let _admission = managed_play_start_admission()?;
        self.start_server_inner(addr, Some(transport))
    }

    fn start_server_inner(&self, addr: SocketAddr, transport: Option<TransportConfig>) -> Result<(), NetError> {
        self.runtime
            .start_with_transport(SessionRole::Server, addr, transport.map(Into::into))?;
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.connections.clear();
        state.pending_dials.clear();
        drop(state);
        self.started();
        Ok(())
    }

    /// Start an authoritative server and wait only for the local endpoint to
    /// bind. Peer activity remains asynchronous. This is the authority FFI
    /// contract; regular Rust gameplay code can continue using
    /// [`Self::start_server`] when it does not need a receipt.
    pub fn start_server_and_wait(&self, addr: SocketAddr, timeout: Duration) -> Result<(), NetError> {
        self.start_authority_and_wait(SessionRole::Server, addr, None, timeout)
    }

    /// Explicit-transport variant of [`Self::start_server_and_wait`].
    pub fn start_server_with_and_wait(
        &self,
        addr: SocketAddr,
        transport: TransportConfig,
        timeout: Duration,
    ) -> Result<(), NetError> {
        self.start_authority_and_wait(SessionRole::Server, addr, Some(transport), timeout)
    }

    /// Start an authoritative listen-host endpoint bound to `addr`.
    ///
    /// The local participant is represented by the gameplay layer rather
    /// than a self-connection through the transport.
    pub fn start_host(&self, addr: SocketAddr) -> Result<(), NetError> {
        let _admission = managed_play_start_admission()?;
        self.start_host_inner(addr, None)
    }

    /// Start a listen host atomically with its restartable transport
    /// configuration.
    pub fn start_host_with(&self, addr: SocketAddr, transport: TransportConfig) -> Result<(), NetError> {
        let _admission = managed_play_start_admission()?;
        self.start_host_inner(addr, Some(transport))
    }

    fn start_host_inner(&self, addr: SocketAddr, transport: Option<TransportConfig>) -> Result<(), NetError> {
        self.runtime
            .start_with_transport(SessionRole::Host, addr, transport.map(Into::into))?;
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.connections.clear();
        state.pending_dials.clear();
        drop(state);
        self.started();
        Ok(())
    }

    /// Explicit-transport host start that acknowledges the local bind before
    /// returning. No transport self-connection is created.
    pub fn start_host_with_and_wait(
        &self,
        addr: SocketAddr,
        transport: TransportConfig,
        timeout: Duration,
    ) -> Result<(), NetError> {
        self.start_authority_and_wait(SessionRole::Host, addr, Some(transport), timeout)
    }

    #[cfg(any(feature = "quic", feature = "websocket"))]
    pub fn start_server_with_options(
        &self,
        options: crate::core::transport::listeners::NetworkServerOptions,
        timeout: Duration,
    ) -> Result<(), NetError> {
        self.start_server_with_and_wait(options.primary_address(), TransportConfig::listeners(options), timeout)
    }

    #[cfg(any(feature = "quic", feature = "websocket"))]
    pub fn start_host_with_options(
        &self,
        options: crate::core::transport::listeners::NetworkServerOptions,
        timeout: Duration,
    ) -> Result<(), NetError> {
        self.start_host_with_and_wait(options.primary_address(), TransportConfig::listeners(options), timeout)
    }

    fn start_authority_and_wait(
        &self,
        role: SessionRole,
        addr: SocketAddr,
        transport: Option<TransportConfig>,
        timeout: Duration,
    ) -> Result<(), NetError> {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (role, addr, transport, timeout);
            Err(NetError::Transport(
                "authority start-and-wait is unsupported on wasm".into(),
            ))
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let _admission = managed_play_start_admission()?;
            debug_assert!(matches!(role, SessionRole::Server | SessionRole::Host));
            let receipt = self
                .runtime
                .start_with_transport_ack(role, addr, transport.map(Into::into))?;
            {
                let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                state.connections.clear();
                state.pending_dials.clear();
            }

            let deadline = Instant::now() + timeout;
            loop {
                self.owner.pump();
                match receipt.try_recv() {
                    Ok(Ok(())) => {
                        self.started();
                        return Ok(());
                    }
                    Ok(Err(error)) => return Err(NetError::Transport(error)),
                    Err(flume::TryRecvError::Disconnected) => {
                        return Err(NetError::Transport(
                            "network authority start receipt disconnected".into(),
                        ));
                    }
                    Err(flume::TryRecvError::Empty) => {}
                }
                if Instant::now() >= deadline {
                    let _ = self.stop();
                    self.owner.pump();
                    return Err(NetError::Transport(format!(
                        "network authority endpoint did not bind within {} ms",
                        timeout.as_millis()
                    )));
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }

    /// Stop the active endpoint. Completion is observable through
    /// [`Self::status`]; the driver remains available for a later restart.
    pub fn stop(&self) -> Result<(), NetError> {
        self.runtime.stop()
    }

    /// Stop the endpoint and wait for transport teardown to complete.
    ///
    /// Local drivers are pumped directly. Background drivers are observed
    /// with a bounded wait, so callers can restart immediately after this
    /// method returns without racing the `Stopping` state.
    pub fn stop_and_wait(&self, timeout: Duration) -> Result<(), NetError> {
        self.stop()?;
        if self.status().state == SessionState::Stopped {
            return Ok(());
        }

        #[cfg(target_arch = "wasm32")]
        {
            self.owner.pump();
            if self.status().state == SessionState::Stopped {
                return Ok(());
            }
            Err(NetError::Transport(format!(
                "network session did not stop during one wasm pump; blocking for {} ms is unsupported",
                timeout.as_millis()
            )))
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let deadline = Instant::now() + timeout;
            loop {
                self.owner.pump();
                if self.status().state == SessionState::Stopped {
                    return Ok(());
                }
                if Instant::now() >= deadline {
                    return Err(NetError::Transport(format!(
                        "network session did not stop within {} ms",
                        timeout.as_millis()
                    )));
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }

    /// What the running server or host listens on, in listener order, each with
    /// the port it really has when port 0 was asked for. Empty when no server
    /// or host runs, and for an in-memory transport, which has no address.
    pub fn bound_endpoints(&self) -> Vec<NetworkEndpoint> {
        self.runtime.bound_endpoints()
    }

    /// What the session listens on, unless it does not listen or `known` is
    /// its generation.
    #[cfg(any(feature = "quic", feature = "websocket"))]
    pub(crate) fn newly_bound(&self, known: SessionGeneration) -> Option<(SessionGeneration, BoundListeners)> {
        self.runtime.newly_bound(known)
    }

    /// Current role, state, and generation.
    pub(crate) fn status(&self) -> SessionStatus {
        self.runtime.status()
    }

    /// Server-issued identity for this client in the authority's connection-id
    /// namespace. This intentionally differs from the endpoint-local handle
    /// returned by [`Self::start_client`] / [`Self::connect`]. It becomes
    /// available after the reliable assignment control frame arrives and is
    /// cleared on disconnect, stop, and restart.
    pub fn authoritative_client_id(&self) -> Option<ConnectionId> {
        self.runtime.authoritative_client_id()
    }

    /// Validated server-side join-ticket identity for a connected client.
    /// The snapshot is installed before `NetEvent::Connected` is published
    /// and is removed before its matching disconnect becomes visible.
    pub fn authenticated_identity(&self, conn: ConnectionId) -> Option<JoinTicketIdentity> {
        self.authenticated_client_data(conn).and_then(|data| data.join_ticket)
    }

    pub(crate) fn authenticated_client_data(&self, conn: ConnectionId) -> Option<ClientData> {
        self.runtime.connection_record(conn)?.client_data
    }

    /// Start listening on `addr`. Returns immediately; readiness surfaces
    /// as `NetEvent::Error` (failed) or implicitly via subsequent
    /// `Connected` events.
    pub fn listen(&self, addr: SocketAddr) -> Result<(), NetError> {
        self.start_server(addr)
    }

    /// Start listening with an explicit transport configuration.
    pub fn listen_with(&self, addr: SocketAddr, transport: TransportConfig) -> Result<(), NetError> {
        self.start_server_with(addr, transport)
    }

    /// Initiate a connection to `addr`. Returns a `ConnectionId` immediately
    /// (the actual handshake completes asynchronously and surfaces as
    /// `NetEvent::Connected`).
    ///
    /// **Idempotency:** if a previous `connect(addr)` issued
    /// the same `addr` has not yet resolved (no `Connected` /
    /// `Disconnected` / `Error` event observed for the connection), this
    /// returns the previously-issued `ConnectionId`. This prevents
    /// reconnect loops from accumulating parallel dials.
    pub fn connect(&self, addr: SocketAddr) -> Result<ConnectionId, NetError> {
        let _admission = managed_play_start_admission()?;
        let status = self.status();
        if status.state == SessionState::Stopping {
            return Err(NetError::Transport(
                "cannot connect while network session is stopping".into(),
            ));
        }
        // Check the pending-dial map first.
        {
            let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(existing) = st.pending_dials.get(&addr) {
                return Ok(*existing);
            }
        }
        let conn = if status.state == SessionState::Stopped {
            self.start_client_inner(addr, None)?
        } else {
            self.runtime.connect(addr)?
        };
        {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.pending_dials.insert(addr, conn);
        }
        Ok(conn)
    }

    /// Start a stopped client session with explicit transport configuration.
    /// Transport security cannot be changed on an already-active endpoint.
    pub fn connect_with(&self, addr: SocketAddr, transport: TransportConfig) -> Result<ConnectionId, NetError> {
        let _admission = managed_play_start_admission()?;
        if self.status().state != SessionState::Stopped {
            return Err(NetError::Transport(
                "cannot change transport configuration while a network session is active".into(),
            ));
        }
        self.start_client_inner(addr, Some(transport))
    }

    /// Close a connection. `NetEvent::Disconnected` follows.
    pub fn disconnect(&self, conn: ConnectionId) -> Result<(), NetError> {
        self.runtime.send(NetCommand::Disconnect(conn))
    }

    /// Simulate `conditions` for the messages the driver sends and receives
    /// from now on, until the session ends.
    pub(crate) fn set_link_conditions(&self, conditions: LinkConditions) -> Result<(), NetError> {
        self.runtime.send(NetCommand::SetLinkConditions(conditions))
    }

    /// Cancel a pending `connect`. If the handshake has not
    /// yet completed the in-flight attempt is dropped; if it has, this is
    /// equivalent to `disconnect`.
    ///
    /// `connect(addr)` returns the same `ConnectionId` while a dial is in
    /// flight, so reconnect loops do not accumulate parallel dials;
    /// `cancel_connect` is only needed to abandon a dial without
    /// transitioning through the connected state.
    ///
    /// Returns `Result` so the caller can distinguish "cancel
    /// posted" from "command queue closed". The dedup-map entry is
    /// always dropped first regardless of queue state.
    pub fn cancel_connect(&self, conn: ConnectionId) -> Result<(), NetError> {
        // Drop the dedup-map entry first so a subsequent `connect(addr)`
        // issues a fresh dial rather than returning the cancelled id.
        self.clear_pending_dial_for(conn);
        self.runtime.send(NetCommand::CancelConnect(conn))
    }

    /// Snapshot of currently-known connections.
    pub fn connections(&self) -> Vec<ConnectionId> {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).connections.clone()
    }

    /// The connections of [`Self::connections`] that are still open, with what
    /// the driver knows of each.
    pub(crate) fn connection_records(&self) -> Vec<(ConnectionId, ConnectionRecord)> {
        self.connections()
            .into_iter()
            .filter_map(|conn| Some((conn, self.runtime.connection_record(conn)?)))
            .collect()
    }

    /// Snapshot current runtime counters.
    pub fn stats(&self) -> NetStats {
        self.runtime.stats()
    }

    /// Generation-scoped number of ECS lifecycle records discarded because
    /// the bounded engine event queue overflowed.
    pub fn engine_events_dropped(&self) -> u64 {
        self.runtime.engine_events_dropped()
    }
}

impl Drop for NetSession {
    fn drop(&mut self) {
        let _ = self.owner.shutdown_unobserved();
    }
}

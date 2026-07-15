use super::*;

// ---------------------------------------------------------------------------
// Public transport handle
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub(super) struct ServerAdmissionLimits {
    pub(super) pending_handshakes: usize,
    pub(super) active_connections: usize,
    pub(super) sender_queue: usize,
}

impl Default for ServerAdmissionLimits {
    fn default() -> Self {
        Self {
            pending_handshakes: MAX_PENDING_HANDSHAKES,
            active_connections: MAX_ACCEPTED_CONNECTIONS,
            sender_queue: ACCEPTED_SENDER_QUEUE_CAPACITY,
        }
    }
}

/// QUIC transport implementing the `Transport` trait.
///
/// Owns a tokio `Runtime` and a `quinn::Endpoint`. Spawns background tasks
/// for accepting / driving connections; the synchronous `poll` method
/// drains an inbound flume channel.
pub struct QuicTransport {
    pub(super) runtime: Option<Runtime>,
    pub(super) endpoint: Endpoint,
    pub(super) inbound_rx: Receiver<QueuedInboundEvent>,
    pub(super) inbound_tx: FlumeSender<QueuedInboundEvent>,
    pub(super) inbound_byte_budget: Arc<ByteBudget>,
    /// Per-connection send command channels.
    pub(super) senders: HashMap<QuicConnId, ConnectionSender>,
    /// Completion latches retained after nonblocking disconnect so transport
    /// teardown can give the corresponding drivers one bounded grace window.
    pub(super) retiring_drivers: Vec<mpsc::Receiver<()>>,
    /// Validated server-side identity metadata awaiting transfer into the
    /// engine connection-id namespace. Entries are consumed exactly once by
    /// the runtime when it handles the corresponding Connected event.
    pub(super) authenticated_clients: HashMap<QuicConnId, ClientData>,
    /// Server-side auth handler. Consulted by the acceptor task on every
    /// incoming connection. `Reject` closes the connection before any
    /// `Connected` event is emitted.
    pub(super) auth_handler: Option<Arc<dyn AuthHandler>>,
    /// Client credential presented on the first bidirectional stream after
    /// TLS. Servers never retain a credential.
    pub(super) client_credentials: Option<NetworkCredentials>,
    /// Explicit TLS name selected by the safe client trust API. Raw Quinn
    /// configurations and the secure default use the peer IP address.
    pub(super) server_name: Option<String>,
}

impl QuicTransport {
    /// Create a listening endpoint with a validated DER identity and an
    /// application authorization handler.
    pub fn listen_with_identity_and_auth(
        addr: SocketAddr,
        identity: &QuicServerIdentity,
        auth: Arc<dyn AuthHandler>,
    ) -> Result<Self, TransportError> {
        Self::listen_with_config(addr, make_server_config(identity)?, auth)
    }

    /// Create a listening endpoint with an explicit production server
    /// configuration. This is the certificate/key injection point used by
    /// [`super::super::TransportConfig::Quic`].
    ///
    /// Raw Quinn configurations are opaque after construction, so callers of
    /// this escape hatch must advertise [`QUIC_ALPN_PROTOCOL`] themselves.
    pub fn listen_with_config(
        addr: SocketAddr,
        server_cfg: ServerConfig,
        auth: Arc<dyn AuthHandler>,
    ) -> Result<Self, TransportError> {
        Self::listen_with_config_and_limits(
            addr,
            server_cfg,
            auth,
            ServerAdmissionLimits::default(),
        )
    }

    pub(super) fn listen_with_config_and_limits(
        addr: SocketAddr,
        server_cfg: ServerConfig,
        auth: Arc<dyn AuthHandler>,
        admission_limits: ServerAdmissionLimits,
    ) -> Result<Self, TransportError> {
        let verifier_pool = process_auth_verifier_pool().map_err(TransportError::Other)?;
        Self::listen_with_config_limits_and_verifier(
            addr,
            server_cfg,
            auth,
            admission_limits,
            verifier_pool,
        )
    }

    pub(super) fn listen_with_config_limits_and_verifier(
        addr: SocketAddr,
        server_cfg: ServerConfig,
        auth: Arc<dyn AuthHandler>,
        admission_limits: ServerAdmissionLimits,
        verifier_pool: AuthVerifierPool,
    ) -> Result<Self, TransportError> {
        let _ = rustls::crypto::ring::default_provider().install_default();

        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .map_err(|e| TransportError::Other(format!("tokio: {e}")))?;
        let endpoint = {
            let _guard = runtime.enter();
            Endpoint::server(server_cfg, addr)
                .map_err(|e| TransportError::Other(format!("endpoint: {e}")))?
        };
        let (inbound_tx, inbound_rx) = flume::bounded(INBOUND_QUEUE_CAPACITY);
        let inbound_byte_budget = ByteBudget::new(INBOUND_QUEUE_BYTE_BUDGET);
        let mut this = Self {
            runtime: Some(runtime),
            endpoint,
            inbound_rx,
            inbound_tx,
            inbound_byte_budget,
            senders: HashMap::new(),
            retiring_drivers: Vec::new(),
            authenticated_clients: HashMap::new(),
            auth_handler: Some(auth),
            client_credentials: None,
            server_name: None,
        };
        this.spawn_acceptor(admission_limits, verifier_pool);
        Ok(this)
    }

    pub fn client_with_credentials(
        credentials: NetworkCredentials,
    ) -> Result<Self, TransportError> {
        Self::client_with_config_and_credentials(make_client_config()?, credentials)
    }

    pub(in crate::core::transport) fn client_with_credentials_for_peer(
        peer: SocketAddr,
        credentials: NetworkCredentials,
    ) -> Result<Self, TransportError> {
        Self::client_with_config_and_server_name_and_credentials_for_peer(
            make_client_config()?,
            None,
            peer,
            Some(credentials),
        )
    }

    pub fn client_with_trust_and_credentials(
        trust: &QuicClientTrust,
        credentials: NetworkCredentials,
    ) -> Result<Self, TransportError> {
        Self::client_with_config_and_server_name_and_credentials(
            make_client_config_with_trust(trust)?,
            Some(trust.server_name.clone()),
            Some(credentials),
        )
    }

    pub(in crate::core::transport) fn client_with_trust_and_credentials_for_peer(
        trust: &QuicClientTrust,
        peer: SocketAddr,
        credentials: NetworkCredentials,
    ) -> Result<Self, TransportError> {
        Self::client_with_config_and_server_name_and_credentials_for_peer(
            make_client_config_with_trust(trust)?,
            Some(trust.server_name.clone()),
            peer,
            Some(credentials),
        )
    }

    /// Create a transport in *client* mode using the **insecure** verifier
    /// that trusts any server cert. Gated behind the `insecure-skip-verify`
    /// feature so production cdylibs cannot accidentally link this path.
    ///
    /// Tests, smoke examples, and local dev tools that dial a self-signed
    /// peer use this; anyone else must not.
    #[cfg(any(test, feature = "insecure-skip-verify"))]
    pub(in crate::core::transport) fn client_with_insecure_verifier_and_credentials_for_peer(
        peer: SocketAddr,
        credentials: NetworkCredentials,
    ) -> Result<Self, TransportError> {
        Self::client_with_config_and_server_name_and_credentials_for_peer(
            make_client_config_insecure()?,
            None,
            peer,
            Some(credentials),
        )
    }

    /// Create a client endpoint with an explicit Quinn configuration. The
    /// caller controls root certificates, client identity, and transport
    /// limits; Acacia never weakens verification in this path. The caller
    /// must also advertise [`QUIC_ALPN_PROTOCOL`].
    pub fn client_with_config_and_credentials(
        client_cfg: ClientConfig,
        credentials: NetworkCredentials,
    ) -> Result<Self, TransportError> {
        Self::client_with_config_and_server_name_and_credentials(
            client_cfg,
            None,
            Some(credentials),
        )
    }

    pub(in crate::core::transport) fn client_with_config_and_credentials_for_peer(
        client_cfg: ClientConfig,
        peer: SocketAddr,
        credentials: NetworkCredentials,
    ) -> Result<Self, TransportError> {
        Self::client_with_config_and_server_name_and_credentials_for_peer(
            client_cfg,
            None,
            peer,
            Some(credentials),
        )
    }

    pub(super) fn client_with_config_and_server_name_and_credentials(
        client_cfg: ClientConfig,
        server_name: Option<String>,
        credentials: Option<NetworkCredentials>,
    ) -> Result<Self, TransportError> {
        Self::client_with_config_and_server_name_at(
            client_cfg,
            server_name,
            SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0),
            credentials,
        )
    }

    fn client_with_config_and_server_name_and_credentials_for_peer(
        client_cfg: ClientConfig,
        server_name: Option<String>,
        peer: SocketAddr,
        credentials: Option<NetworkCredentials>,
    ) -> Result<Self, TransportError> {
        let bind_ip = match peer {
            SocketAddr::V4(_) => IpAddr::V4(Ipv4Addr::UNSPECIFIED),
            SocketAddr::V6(_) => IpAddr::V6(Ipv6Addr::UNSPECIFIED),
        };
        Self::client_with_config_and_server_name_at(
            client_cfg,
            server_name,
            SocketAddr::new(bind_ip, 0),
            credentials,
        )
    }

    fn client_with_config_and_server_name_at(
        client_cfg: ClientConfig,
        server_name: Option<String>,
        bind_addr: SocketAddr,
        credentials: Option<NetworkCredentials>,
    ) -> Result<Self, TransportError> {
        let _ = rustls::crypto::ring::default_provider().install_default();

        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .map_err(|e| TransportError::Other(format!("tokio: {e}")))?;
        let mut endpoint = {
            let _guard = runtime.enter();
            Endpoint::client(bind_addr)
                .map_err(|e| TransportError::Other(format!("endpoint: {e}")))?
        };
        endpoint.set_default_client_config(client_cfg);
        let (inbound_tx, inbound_rx) = flume::bounded(INBOUND_QUEUE_CAPACITY);
        let inbound_byte_budget = ByteBudget::new(INBOUND_QUEUE_BYTE_BUDGET);
        Ok(Self {
            runtime: Some(runtime),
            endpoint,
            inbound_rx,
            inbound_tx,
            inbound_byte_budget,
            senders: HashMap::new(),
            retiring_drivers: Vec::new(),
            authenticated_clients: HashMap::new(),
            auth_handler: None,
            client_credentials: credentials,
            server_name,
        })
    }
}

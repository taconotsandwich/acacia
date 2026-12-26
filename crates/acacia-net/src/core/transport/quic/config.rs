use super::*;

pub const MAX_FRAME_BYTES: usize = crate::core::limits::MAX_TRANSPORT_FRAME_BYTES;

/// Capacity of the per-transport inbound flume channel. Sized for
/// roughly three seconds of headroom at a 60 Hz engine tick with 50 inbound
/// messages per frame (3 * 60 * 50 = 9000). The channel sits between the
/// async reader tasks and the synchronous `poll` drain on the engine
/// thread; its bound keeps a slow or stalled engine from accumulating
/// frames without limit. While it is full, a stream's reader waits with its
/// frame and QUIC flow control holds the peer back; a datagram is dropped
/// with a per-connection rate-limited `tracing::warn`.
pub const INBOUND_QUEUE_CAPACITY: usize = 9000;

/// Maximum received payload bytes waiting in one transport's engine-facing
/// queue. Count and byte ceilings are both enforced; draining in `poll`
/// releases the reservation as ownership passes to the engine.
pub const INBOUND_QUEUE_BYTE_BUDGET: usize = 64 * 1024 * 1024;

/// Bytes of `INBOUND_QUEUE_BYTE_BUDGET` that are a connection's own: what the
/// other open connections hold never keeps it from them. A frame that fits in
/// what is free of them needs nothing else of the budget.
pub(super) const INBOUND_GUARANTEED_BYTES_PER_CONNECTION: usize = 24 * 1024;

/// The guaranteed bytes of every connection a server accepts at once.
pub(super) const INBOUND_GUARANTEED_BYTE_BUDGET: usize =
    MAX_ACCEPTED_CONNECTIONS * INBOUND_GUARANTEED_BYTES_PER_CONNECTION;

/// What `INBOUND_QUEUE_BYTE_BUDGET` leaves for the frames that do not fit in
/// their connection's guaranteed bytes.
pub(super) const INBOUND_SHARED_BYTE_BUDGET: usize = INBOUND_QUEUE_BYTE_BUDGET - INBOUND_GUARANTEED_BYTE_BUDGET;

/// Maximum stream payload bytes one connection holds of
/// `INBOUND_SHARED_BYTE_BUDGET`, from the frame's reservation until `poll`
/// hands it to the engine. A frame takes its whole length from this budget
/// before the shared one, so a peer that fills it waits alone and leaves the
/// rest of the shared budget to other peers. It is a megabyte more than one
/// maximum-size frame, so the peer's smaller frames on other streams are
/// still taken while such a frame is held. Reservations are served in order:
/// a frame behind a second large one waits with it, unless it fits in the
/// connection's guaranteed bytes.
pub const INBOUND_BYTE_BUDGET_PER_CONNECTION: usize = MAX_FRAME_BYTES + 1024 * 1024;

// A peer that fills its budget leaves another one room for a maximum-size
// frame.
const _: () = assert!(INBOUND_BYTE_BUDGET_PER_CONNECTION + MAX_FRAME_BYTES <= INBOUND_SHARED_BYTE_BUDGET);

/// How far behind `FRAME_BODY_MIN_BYTES_PER_SECOND` a stream frame's body
/// may fall, counted from the reservation of its bytes across the
/// connection's active stream bodies.
pub(super) const FRAME_BODY_DEADLINE_BASE: Duration = Duration::from_secs(5);

/// Slowest link a connection's stream bodies are waited for: 512 kbit/s.
/// A peer is held to it at every byte across its active stream bodies,
/// crediting at most `INBOUND_BYTE_BUDGET_PER_CONNECTION` (17 MiB, 272 s)
/// of sibling stream progress to one frame, so a maximum-size frame (16 MiB,
/// 256 s) may take up to 256 seconds for its own bytes plus up to 272
/// seconds of sibling progress on top of `FRAME_BODY_DEADLINE_BASE`.
pub(super) const FRAME_BODY_MIN_BYTES_PER_SECOND: usize = 64 * 1024;

/// Application close code and reason for a peer whose frame body missed its
/// deadline. The whole connection closes: a reliable stream that lost a
/// frame can no longer deliver the messages behind it in order.
pub(super) const FRAME_DEADLINE_CLOSE_CODE: u32 = 4;
pub(super) const FRAME_DEADLINE_REASON: &[u8] = b"frame body deadline missed";

/// Maximum payload bytes queued or actively written for one connection.
/// This permits one maximum-size frame while preventing the 1,024 command
/// slots from each retaining a maximum-size payload.
pub const OUTBOUND_BYTE_BUDGET_PER_CONNECTION: usize = MAX_FRAME_BYTES;

/// Bytes a peer of a server may send on one stream before a reader has taken
/// them. A stream whose frame waits for its reservation is not read, and the
/// QUIC library holds what the peer sends on it meanwhile, outside the
/// budgets above, also on streams opened before the peer's credential is
/// checked. The library's own default lets a peer park five times as much on
/// every stream it may have open. A reader gives the window back as it
/// reads, so a stream carries this much in a round trip: only a frame larger
/// than it arrives slower, and only on a slow link. The limit is one for each
/// stream and not one for the connection, which a peer's waiting frames
/// could fill, stalling the frame it is still sending until that misses its
/// deadline.
pub(super) const STREAM_RECEIVE_WINDOW: u32 = 256 * 1024;

/// Versioned TLS application protocol negotiated by every Acacia-built QUIC
/// endpoint. A version change here is a wire-compatibility boundary: peers
/// with no common ALPN fail during the TLS handshake before game traffic is
/// accepted.
pub const QUIC_ALPN: &[u8] = b"acacia-game";

/// Maximum number of server handshakes that may execute concurrently.
/// Additional QUIC Initial packets are refused before a task is spawned.
pub const MAX_PENDING_HANDSHAKES: usize = 128;

/// Maximum number of accepted server-side connections. The permit is held
/// until the connection driver exits, including while a lifecycle event is
/// waiting for the bounded engine queue to drain.
pub const MAX_ACCEPTED_CONNECTIONS: usize = 1024;

/// Capacity of the acceptor-to-engine sender publication queue. Keeping this
/// equal to the active-connection ceiling ensures a stalled engine cannot
/// grow hidden per-connection state without bound.
pub const ACCEPTED_SENDER_QUEUE_CAPACITY: usize = MAX_ACCEPTED_CONNECTIONS;

/// Maximum time a TLS-established peer may spend presenting and validating
/// its first-stream application credential.
pub const AUTH_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);

/// Maximum aggregate time for graceful connection-driver completion,
/// endpoint idle, and owned-runtime shutdown. Every phase and connection
/// shares one deadline so teardown latency is independent of peer count.
pub(super) const CONNECTION_DRIVER_SHUTDOWN_TIMEOUT: Duration = Duration::from_millis(500);

pub(super) const AUTH_PROTOCOL_MAGIC: u32 = 0x4143_4E41; // "ACNA"
pub(super) const AUTH_PROTOCOL_VERSION: u8 = 0;
pub(super) const AUTH_REQUEST_HEADER_BYTES: usize = 8;
pub(super) const AUTH_ACK_BYTES: usize = 6;
pub(super) const AUTH_ACK_ACCEPTED: u8 = 0;
pub(super) const AUTH_ACK_REJECTED: u8 = 1;

/// Minimum interval between "inbound channel full" warnings per
/// connection. Without rate limiting an overloaded engine could burn the
/// log with one warning per dropped frame.
pub(super) const INBOUND_OVERFLOW_WARN_INTERVAL: std::time::Duration = std::time::Duration::from_secs(1);
pub(super) const ADMISSION_OVERFLOW_WARN_INTERVAL: std::time::Duration = std::time::Duration::from_secs(1);

pub(super) const SERVER_BUSY_CLOSE_CODE: u32 = 3;
pub(super) const SERVER_BUSY_REASON: &[u8] = b"server connection capacity reached";

/// Connection identifier in the QUIC world.
pub type QuicConnId = u64;

// ---------------------------------------------------------------------------
// Cert / verifier plumbing
// ---------------------------------------------------------------------------

/// Maximum certificate count accepted by the safe QUIC configuration API.
pub const MAX_CERTIFICATE_CHAIN_LENGTH: usize = 16;
/// Maximum size of one DER certificate accepted by the safe QUIC API.
pub const MAX_CERTIFICATE_DER_BYTES: usize = 1024 * 1024;
/// Maximum DER private-key size accepted by the safe QUIC API.
pub const MAX_PRIVATE_KEY_DER_BYTES: usize = 64 * 1024;
/// Maximum TLS server-name length accepted by the safe QUIC API.
pub const MAX_SERVER_NAME_BYTES: usize = 253;

/// Invalid QUIC TLS identity or trust configuration.
#[derive(Debug, thiserror::Error)]
pub enum QuicConfigError {
    #[error("TLS server name is empty")]
    EmptyServerName,
    #[error("TLS server name exceeds {MAX_SERVER_NAME_BYTES} bytes")]
    ServerNameTooLong,
    #[error("invalid TLS server name: {0}")]
    InvalidServerName(#[source] rustls::pki_types::InvalidDnsNameError),
    #[error("server certificate chain is empty")]
    EmptyCertificateChain,
    #[error("server certificate chain exceeds {MAX_CERTIFICATE_CHAIN_LENGTH} certificates")]
    CertificateChainTooLong,
    #[error("certificate {index} is empty")]
    EmptyCertificate { index: usize },
    #[error("certificate {index} exceeds {MAX_CERTIFICATE_DER_BYTES} bytes")]
    CertificateTooLarge { index: usize },
    #[error("private key is empty")]
    EmptyPrivateKey,
    #[error("private key exceeds {MAX_PRIVATE_KEY_DER_BYTES} bytes")]
    PrivateKeyTooLarge,
    #[error("invalid DER certificate {index}: {source}")]
    InvalidCertificate {
        index: usize,
        #[source]
        source: rustls::Error,
    },
    #[error("invalid DER private key: {0}")]
    InvalidPrivateKey(String),
    #[error("local development identity generation failed: {0}")]
    DevelopmentIdentity(#[source] rcgen::Error),
}

impl QuicConfigError {
    pub(crate) fn into_net_error(self) -> crate::core::error::NetError {
        crate::core::error::NetError::Transport(self.to_string())
    }
}

fn validate_server_name(server_name: impl Into<String>) -> Result<String, QuicConfigError> {
    let server_name = server_name.into();
    if server_name.is_empty() {
        return Err(QuicConfigError::EmptyServerName);
    }
    if server_name.len() > MAX_SERVER_NAME_BYTES {
        return Err(QuicConfigError::ServerNameTooLong);
    }
    ServerName::try_from(server_name.clone()).map_err(QuicConfigError::InvalidServerName)?;
    Ok(server_name)
}

fn validate_certificates(certificates: &[Vec<u8>]) -> Result<(), QuicConfigError> {
    if certificates.is_empty() {
        return Err(QuicConfigError::EmptyCertificateChain);
    }
    if certificates.len() > MAX_CERTIFICATE_CHAIN_LENGTH {
        return Err(QuicConfigError::CertificateChainTooLong);
    }
    for (index, certificate) in certificates.iter().enumerate() {
        if certificate.is_empty() {
            return Err(QuicConfigError::EmptyCertificate { index });
        }
        if certificate.len() > MAX_CERTIFICATE_DER_BYTES {
            return Err(QuicConfigError::CertificateTooLarge { index });
        }
        let mut parser = rustls::RootCertStore::empty();
        parser
            .add(CertificateDer::from(certificate.clone()))
            .map_err(|source| QuicConfigError::InvalidCertificate { index, source })?;
    }
    Ok(())
}

/// A zeroizing private-key allocation with a permanently redacted debug view.
pub(super) struct SecretPrivateKeyDer(Zeroizing<Vec<u8>>);

impl std::fmt::Debug for SecretPrivateKeyDer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<redacted private key>")
    }
}

impl SecretPrivateKeyDer {
    fn new(bytes: Vec<u8>) -> Self {
        Self(Zeroizing::new(bytes))
    }

    fn as_bytes(&self) -> &[u8] {
        self.0.as_slice()
    }
}

/// Server certificate chain and private key in DER form.
///
/// The first certificate is the leaf certificate. Remaining entries are
/// intermediates in presentation order. Identity clones share the key
/// allocation, which is zeroized when the final clone drops. The private key
/// bytes are never included in `Debug` output.
#[derive(Clone)]
pub struct NetworkServerIdentity {
    pub(super) certificate_chain_der: Vec<Vec<u8>>,
    pub(super) private_key_der: Arc<SecretPrivateKeyDer>,
}

impl std::fmt::Debug for NetworkServerIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NetworkServerIdentity")
            .field("certificate_count", &self.certificate_chain_der.len())
            .field("private_key", &"<redacted>")
            .finish()
    }
}

impl NetworkServerIdentity {
    /// Construct a server identity from a leaf-first DER certificate chain
    /// and a PKCS#8, PKCS#1, or SEC1 DER private key.
    pub fn from_der(
        certificate_chain_der: Vec<Vec<u8>>,
        private_key_der: Vec<u8>,
    ) -> Result<Self, crate::core::error::NetError> {
        Self::from_der_detailed(certificate_chain_der, private_key_der).map_err(QuicConfigError::into_net_error)
    }

    pub(crate) fn from_der_detailed(
        certificate_chain_der: Vec<Vec<u8>>,
        private_key_der: Vec<u8>,
    ) -> Result<Self, QuicConfigError> {
        // Wrap the moved secret before any fallible validation so every
        // return path, including an invalid certificate chain, wipes it.
        let private_key_der = SecretPrivateKeyDer::new(private_key_der);
        validate_certificates(&certificate_chain_der)?;
        if private_key_der.as_bytes().is_empty() {
            return Err(QuicConfigError::EmptyPrivateKey);
        }
        if private_key_der.as_bytes().len() > MAX_PRIVATE_KEY_DER_BYTES {
            return Err(QuicConfigError::PrivateKeyTooLarge);
        }
        PrivateKeyDer::try_from(private_key_der.as_bytes())
            .map_err(|error| QuicConfigError::InvalidPrivateKey(format!("{error:?}")))?;
        Ok(Self {
            certificate_chain_der,
            private_key_der: Arc::new(private_key_der),
        })
    }

    /// Leaf-first DER certificate chain suitable for persistence.
    pub fn certificate_chain_der(&self) -> &[Vec<u8>] {
        &self.certificate_chain_der
    }

    /// DER private key suitable for persistence. Keep these bytes secret.
    pub fn export_private_key_der(&self) -> &[u8] {
        self.private_key_der.as_bytes()
    }
}

#[derive(Clone, Debug)]
pub(super) enum QuicTrustRoots {
    WebPki,
    Custom(Vec<Vec<u8>>),
    PinnedCertificate(Vec<u8>),
}

/// Verified client-side trust policy and expected TLS server name.
#[derive(Clone, Debug)]
pub struct QuicClientTrust {
    pub(super) server_name: String,
    pub(super) roots: QuicTrustRoots,
}

impl QuicClientTrust {
    /// Verify against Mozilla's WebPKI root set and the expected DNS name or
    /// IP address.
    pub fn webpki(server_name: impl Into<String>) -> Result<Self, crate::core::error::NetError> {
        Self::webpki_detailed(server_name).map_err(QuicConfigError::into_net_error)
    }

    pub(crate) fn webpki_detailed(server_name: impl Into<String>) -> Result<Self, QuicConfigError> {
        Ok(Self {
            server_name: validate_server_name(server_name)?,
            roots: QuicTrustRoots::WebPki,
        })
    }

    /// Verify against caller-provided DER trust anchors and the expected DNS
    /// name or IP address.
    pub fn custom_roots(
        server_name: impl Into<String>,
        roots_der: Vec<Vec<u8>>,
    ) -> Result<Self, crate::core::error::NetError> {
        Self::custom_roots_detailed(server_name, roots_der).map_err(QuicConfigError::into_net_error)
    }

    pub(crate) fn custom_roots_detailed(
        server_name: impl Into<String>,
        roots_der: Vec<Vec<u8>>,
    ) -> Result<Self, QuicConfigError> {
        validate_certificates(&roots_der)?;
        Ok(Self {
            server_name: validate_server_name(server_name)?,
            roots: QuicTrustRoots::Custom(roots_der),
        })
    }

    /// Trust exactly one DER leaf certificate and still validate its
    /// signature, validity window, and expected DNS name or IP address.
    ///
    /// This is the safe local-development path. Unlike a trust-all verifier,
    /// another self-signed certificate is rejected.
    pub fn pinned_certificate(
        server_name: impl Into<String>,
        certificate_der: Vec<u8>,
    ) -> Result<Self, crate::core::error::NetError> {
        Self::pinned_certificate_detailed(server_name, certificate_der).map_err(QuicConfigError::into_net_error)
    }

    pub(crate) fn pinned_certificate_detailed(
        server_name: impl Into<String>,
        certificate_der: Vec<u8>,
    ) -> Result<Self, QuicConfigError> {
        validate_certificates(std::slice::from_ref(&certificate_der))?;
        Ok(Self {
            server_name: validate_server_name(server_name)?,
            roots: QuicTrustRoots::PinnedCertificate(certificate_der),
        })
    }

    /// Expected TLS DNS name or IP address.
    pub fn server_name(&self) -> &str {
        &self.server_name
    }
}

/// Explicit QUIC endpoint TLS configuration.
#[derive(Clone)]
pub struct QuicEndpointConfig {
    pub(in crate::core::transport) server_identity: Option<NetworkServerIdentity>,
    pub(in crate::core::transport) client_trust: Option<QuicClientTrust>,
    pub(in crate::core::transport) server_authenticator: Option<Arc<dyn AuthHandler>>,
    pub(in crate::core::transport) client_credentials: Option<NetworkCredentials>,
}

impl std::fmt::Debug for QuicEndpointConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QuicEndpointConfig")
            .field("server_identity", &self.server_identity)
            .field("client_trust", &self.client_trust)
            .field(
                "server_authenticator",
                &self.server_authenticator.as_ref().map(|_| "<configured>"),
            )
            .field("client_credentials", &self.client_credentials)
            .finish()
    }
}

impl QuicEndpointConfig {
    /// Configure an authoritative server with required application
    /// authentication.
    pub fn server_authenticated(
        identity: NetworkServerIdentity,
        authenticator: crate::core::join_ticket::JoinTicketAuthenticator,
    ) -> Self {
        Self::server_with_auth(identity, Arc::new(authenticator))
    }

    pub(crate) fn server_with_auth(identity: NetworkServerIdentity, authenticator: Arc<dyn AuthHandler>) -> Self {
        Self {
            server_identity: Some(identity),
            client_trust: None,
            server_authenticator: Some(authenticator),
            client_credentials: None,
        }
    }

    /// Configure a verified client with an explicit join ticket.
    pub fn client_authenticated(trust: QuicClientTrust, credentials: NetworkCredentials) -> Self {
        Self {
            server_identity: None,
            client_trust: Some(trust),
            server_authenticator: None,
            client_credentials: Some(credentials),
        }
    }

    /// Configure both endpoint roles for a restartable world session.
    pub fn with_server_identity(mut self, identity: NetworkServerIdentity) -> Self {
        self.server_identity = Some(identity);
        self
    }

    /// Configure both endpoint roles for a restartable world session.
    pub fn with_client_trust(mut self, trust: QuicClientTrust) -> Self {
        self.client_trust = Some(trust);
        self
    }

    pub fn with_server_authenticator(self, authenticator: crate::core::join_ticket::JoinTicketAuthenticator) -> Self {
        self.with_auth(Arc::new(authenticator))
    }

    pub(crate) fn with_auth(mut self, authenticator: Arc<dyn AuthHandler>) -> Self {
        self.server_authenticator = Some(authenticator);
        self
    }

    pub fn with_client_credentials(mut self, credentials: NetworkCredentials) -> Self {
        self.client_credentials = Some(credentials);
        self
    }
}

/// Generated local-development credentials and exact matching client pin.
///
/// Generation is intentionally explicit and never selected by the default
/// transport. Persist [`Self::certificate_der`] and
/// [`Self::private_key_der`] if the server and client run in separate
/// processes; reconstruct the production-shaped contract with
/// [`NetworkServerIdentity::from_der`] and
/// [`QuicClientTrust::pinned_certificate`].
#[derive(Clone, Debug)]
pub struct QuicLocalDevelopmentIdentity {
    server_name: String,
    identity: NetworkServerIdentity,
    trust: QuicClientTrust,
}

impl QuicLocalDevelopmentIdentity {
    /// Generate a self-signed development identity for `server_name` and an
    /// exact pinned client trust policy for the same certificate.
    ///
    /// The certificate is valid for `server_name` only, except that one for
    /// `localhost` is also valid for that name's addresses, `127.0.0.1` and
    /// `::1`.
    pub fn generate(server_name: impl Into<String>) -> Result<Self, crate::core::error::NetError> {
        Self::generate_detailed(server_name).map_err(QuicConfigError::into_net_error)
    }

    pub(crate) fn generate_detailed(server_name: impl Into<String>) -> Result<Self, QuicConfigError> {
        let server_name = validate_server_name(server_name)?;
        let mut names = vec![server_name.clone()];
        if server_name == "localhost" {
            names.extend(["127.0.0.1", "::1"].map(str::to_owned));
        }
        let certified = rcgen::generate_simple_self_signed(names).map_err(QuicConfigError::DevelopmentIdentity)?;
        let certificate_der = certified.cert.der().to_vec();
        let private_key_der = certified.signing_key.serialize_der();
        let identity = NetworkServerIdentity::from_der_detailed(vec![certificate_der.clone()], private_key_der)?;
        let trust = QuicClientTrust::pinned_certificate_detailed(server_name.clone(), certificate_der)?;
        Ok(Self {
            server_name,
            identity,
            trust,
        })
    }

    pub fn server_name(&self) -> &str {
        &self.server_name
    }

    pub fn server_identity(&self) -> NetworkServerIdentity {
        self.identity.clone()
    }

    pub fn client_trust(&self) -> QuicClientTrust {
        self.trust.clone()
    }

    pub fn certificate_der(&self) -> &[u8] {
        &self.identity.certificate_chain_der[0]
    }

    pub fn private_key_der(&self) -> &[u8] {
        self.identity.export_private_key_der()
    }
}

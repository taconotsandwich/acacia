//! QUIC transport implemented over `quinn` 0.11.
//!
//! Threading model: a tokio runtime owns the `quinn::Endpoint` and spawns
//! per-connection reader / writer tasks. The synchronous `Transport::poll`
//! method drains an inbound flume channel that those tasks feed.
//!
//! Channel mapping:
//! - `ReliableOrdered` -> a single bidirectional QUIC stream opened lazily on
//!   first send. Bytes are length-prefixed within the stream so multiple
//!   messages can ride one stream without confusing the reader.
//! - `ReliableUnordered` -> a fresh unidirectional QUIC stream per send.
//! - `Unreliable`        -> QUIC datagram.
//!
//! TLS identity is explicit. Production servers provide a DER certificate
//! chain and private key, and clients select public WebPKI roots, custom
//! roots, or an exact pinned server certificate together with the expected
//! TLS server name. Local development uses
//! [`QuicLocalDevelopmentIdentity`], which returns a generated identity and
//! the matching pinned client policy as one value. Trust-all remains gated
//! behind `insecure-skip-verify` for legacy test harnesses only.
//!
//! See `prototypes/friction-a.md` lines 156-165 for the original wire
//! plumbing rationale; this implementation reuses the strategy but presents
//! it through the `Transport` trait.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
#[cfg(test)]
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use bytes::Bytes;
use flume::{Receiver, Sender as FlumeSender, TrySendError};
use quinn::crypto::rustls::{QuicClientConfig, QuicServerConfig};
use quinn::{ClientConfig, Endpoint, ServerConfig};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
use tokio::runtime::Runtime;
use tokio::sync::{oneshot, watch, OwnedSemaphorePermit, Semaphore};
use tokio::task::JoinSet;
use zeroize::Zeroizing;

use crate::core::auth::{
    AuthHandler, AuthResult, ClientData, NetworkCredentials, JOIN_TICKET_CREDENTIAL_KIND,
};
use crate::core::channel::ChannelKind;
use crate::core::error::DisconnectReason;
use crate::core::transport::{Transport, TransportContext, TransportError, TransportEvent};

/// Per-frame size cap (encoder and reader both enforce). 16 MiB matches the
/// common ceiling for QUIC stream-message frameworks and bounds the receiver
/// allocation against a malicious 4-byte length prefix (B7 in W4.5 review).
pub const MAX_FRAME_BYTES: usize = crate::core::limits::MAX_TRANSPORT_FRAME_BYTES;

/// W10 M3: capacity of the per-transport inbound flume channel. Sized for
/// roughly three seconds of headroom at a 60 Hz engine tick with 50 inbound
/// messages per frame (3 * 60 * 50 = 9000). The channel sits between the
/// async reader tasks and the synchronous `poll` drain on the engine
/// thread; an unbounded channel here let a slow or stalled engine
/// accumulate frames without limit and was flagged as M3 in the W9
/// security review. On overflow the sender drops the frame and emits a
/// per-connection rate-limited `tracing::warn`; the QUIC stream itself
/// stays open so the peer is never silently disconnected.
pub const INBOUND_QUEUE_CAPACITY: usize = 9000;

/// Maximum received payload bytes waiting in one transport's engine-facing
/// queue. Count and byte ceilings are both enforced; draining in `poll`
/// releases the reservation as ownership passes to the engine.
pub const INBOUND_QUEUE_BYTE_BUDGET: usize = 64 * 1024 * 1024;

/// Maximum payload bytes queued or actively written for one connection.
/// This permits one maximum-size frame while preventing the 1,024 command
/// slots from each retaining a maximum-size payload.
pub const OUTBOUND_BYTE_BUDGET_PER_CONNECTION: usize = MAX_FRAME_BYTES;

/// Versioned TLS application protocol negotiated by every Acacia-built QUIC
/// endpoint. A version change here is a wire-compatibility boundary: peers
/// with no common ALPN fail during the TLS handshake before game traffic is
/// accepted.
pub const QUIC_ALPN_PROTOCOL: &[u8] = b"acacia-game/1";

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
const CONNECTION_DRIVER_SHUTDOWN_TIMEOUT: Duration = Duration::from_millis(500);
const AUTH_VERIFIER_WORKERS: usize = 4;
const AUTH_VERIFIER_QUEUE_CAPACITY: usize = 64;

const AUTH_PROTOCOL_MAGIC: u32 = 0x4143_4E41; // "ACNA"
const AUTH_PROTOCOL_VERSION: u8 = 1;
const AUTH_REQUEST_HEADER_BYTES: usize = 8;
const AUTH_ACK_BYTES: usize = 6;
const AUTH_ACK_ACCEPTED: u8 = 0;
const AUTH_ACK_REJECTED: u8 = 1;

/// W10 M3: minimum interval between "inbound channel full" warnings per
/// connection. Without rate limiting an overloaded engine could burn the
/// log with one warning per dropped frame.
const INBOUND_OVERFLOW_WARN_INTERVAL: std::time::Duration = std::time::Duration::from_secs(1);
const ADMISSION_OVERFLOW_WARN_INTERVAL: std::time::Duration = std::time::Duration::from_secs(1);

const SERVER_BUSY_CLOSE_CODE: u32 = 3;
const SERVER_BUSY_REASON: &[u8] = b"server connection capacity reached";

/// Connection identifier in the QUIC world.
pub type QuicConnId = u64;

static NEXT_CONN_ID: AtomicU64 = AtomicU64::new(1);

fn next_conn_id() -> QuicConnId {
    NEXT_CONN_ID.fetch_add(1, Ordering::Relaxed)
}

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
#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum QuicConfigError {
    #[error("TLS server name is empty")]
    EmptyServerName,
    #[error("TLS server name exceeds {MAX_SERVER_NAME_BYTES} bytes")]
    ServerNameTooLong,
    #[error("invalid TLS server name: {0}")]
    InvalidServerName(String),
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
    #[error("invalid DER certificate {index}: {reason}")]
    InvalidCertificate { index: usize, reason: String },
    #[error("invalid DER private key: {0}")]
    InvalidPrivateKey(String),
    #[error("local development identity generation failed: {0}")]
    DevelopmentIdentity(String),
}

fn validate_server_name(server_name: impl Into<String>) -> Result<String, QuicConfigError> {
    let server_name = server_name.into();
    if server_name.is_empty() {
        return Err(QuicConfigError::EmptyServerName);
    }
    if server_name.len() > MAX_SERVER_NAME_BYTES {
        return Err(QuicConfigError::ServerNameTooLong);
    }
    ServerName::try_from(server_name.clone())
        .map_err(|error| QuicConfigError::InvalidServerName(error.to_string()))?;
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
            .map_err(|error| QuicConfigError::InvalidCertificate {
                index,
                reason: error.to_string(),
            })?;
    }
    Ok(())
}

/// A zeroizing private-key allocation with a permanently redacted debug view.
struct SecretPrivateKeyDer(Zeroizing<Vec<u8>>);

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
pub struct QuicServerIdentity {
    certificate_chain_der: Vec<Vec<u8>>,
    private_key_der: Arc<SecretPrivateKeyDer>,
}

impl std::fmt::Debug for QuicServerIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QuicServerIdentity")
            .field("certificate_count", &self.certificate_chain_der.len())
            .field("private_key", &"<redacted>")
            .finish()
    }
}

impl QuicServerIdentity {
    /// Construct a server identity from a leaf-first DER certificate chain
    /// and a PKCS#8, PKCS#1, or SEC1 DER private key.
    pub fn from_der(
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
    pub fn private_key_der(&self) -> &[u8] {
        self.private_key_der.as_bytes()
    }
}

#[derive(Clone, Debug)]
enum QuicTrustRoots {
    WebPki,
    Custom(Vec<Vec<u8>>),
    PinnedCertificate(Vec<u8>),
}

/// Verified client-side trust policy and expected TLS server name.
#[derive(Clone, Debug)]
pub struct QuicClientTrust {
    server_name: String,
    roots: QuicTrustRoots,
}

impl QuicClientTrust {
    /// Verify against Mozilla's WebPKI root set and the expected DNS name or
    /// IP address.
    pub fn webpki(server_name: impl Into<String>) -> Result<Self, QuicConfigError> {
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
    pub(super) server_identity: Option<QuicServerIdentity>,
    pub(super) client_trust: Option<QuicClientTrust>,
    pub(super) server_authenticator: Option<Arc<dyn AuthHandler>>,
    pub(super) client_credentials: Option<NetworkCredentials>,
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
        identity: QuicServerIdentity,
        authenticator: Arc<dyn AuthHandler>,
    ) -> Self {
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
    pub fn with_server_identity(mut self, identity: QuicServerIdentity) -> Self {
        self.server_identity = Some(identity);
        self
    }

    /// Configure both endpoint roles for a restartable world session.
    pub fn with_client_trust(mut self, trust: QuicClientTrust) -> Self {
        self.client_trust = Some(trust);
        self
    }

    pub fn with_server_authenticator(mut self, authenticator: Arc<dyn AuthHandler>) -> Self {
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
/// [`QuicServerIdentity::from_der`] and
/// [`QuicClientTrust::pinned_certificate`].
#[derive(Clone, Debug)]
pub struct QuicLocalDevelopmentIdentity {
    server_name: String,
    identity: QuicServerIdentity,
    trust: QuicClientTrust,
}

impl QuicLocalDevelopmentIdentity {
    /// Generate a self-signed development identity for `server_name` and an
    /// exact pinned client trust policy for the same certificate.
    pub fn generate(server_name: impl Into<String>) -> Result<Self, QuicConfigError> {
        let server_name = validate_server_name(server_name)?;
        let certified = rcgen::generate_simple_self_signed(vec![server_name.clone()])
            .map_err(|error| QuicConfigError::DevelopmentIdentity(error.to_string()))?;
        let certificate_der = certified.cert.der().to_vec();
        let private_key_der = certified.signing_key.serialize_der();
        let identity =
            QuicServerIdentity::from_der(vec![certificate_der.clone()], private_key_der)?;
        let trust = QuicClientTrust::pinned_certificate(server_name.clone(), certificate_der)?;
        Ok(Self {
            server_name,
            identity,
            trust,
        })
    }

    pub fn server_name(&self) -> &str {
        &self.server_name
    }

    pub fn server_identity(&self) -> QuicServerIdentity {
        self.identity.clone()
    }

    pub fn client_trust(&self) -> QuicClientTrust {
        self.trust.clone()
    }

    pub fn certificate_der(&self) -> &[u8] {
        &self.identity.certificate_chain_der[0]
    }

    pub fn private_key_der(&self) -> &[u8] {
        self.identity.private_key_der()
    }
}

/// A `ServerCertVerifier` that accepts any cert.
///
/// **DANGEROUS. Tests and harnesses only.** This type is gated behind the
/// `insecure-skip-verify` Cargo feature so the production cdylib never
/// links it. Clients must opt into this verifier explicitly; production
/// clients use [`QuicClientTrust`] with WebPKI roots, custom roots, or an
/// exact certificate pin.
///
/// At startup we log a `tracing::warn!` line naming the verifier so
/// production deploys can `grep -i 'NoVerify'` and confirm it is absent.
#[cfg(any(test, feature = "insecure-skip-verify"))]
#[derive(Debug)]
pub(crate) struct NoVerify(rustls::crypto::CryptoProvider);

#[cfg(any(test, feature = "insecure-skip-verify"))]
impl NoVerify {
    pub(crate) fn new() -> Self {
        Self(rustls::crypto::ring::default_provider())
    }
}

#[cfg(any(test, feature = "insecure-skip-verify"))]
impl rustls::client::danger::ServerCertVerifier for NoVerify {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

#[derive(Debug)]
struct PinnedCertificateVerifier {
    expected_certificate_der: Vec<u8>,
    inner: Arc<rustls::client::WebPkiServerVerifier>,
}

impl rustls::client::danger::ServerCertVerifier for PinnedCertificateVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        if end_entity.as_ref() != self.expected_certificate_der {
            return Err(rustls::Error::InvalidCertificate(
                rustls::CertificateError::ApplicationVerificationFailure,
            ));
        }
        self.inner
            .verify_server_cert(end_entity, intermediates, server_name, ocsp_response, now)
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.inner.supported_verify_schemes()
    }
}

#[derive(Debug)]
struct SingleCertificateResolver(Arc<rustls::sign::CertifiedKey>);

impl rustls::server::ResolvesServerCert for SingleCertificateResolver {
    fn resolve(
        &self,
        _client_hello: rustls::server::ClientHello<'_>,
    ) -> Option<Arc<rustls::sign::CertifiedKey>> {
        Some(self.0.clone())
    }
}

fn make_server_config(identity: &QuicServerIdentity) -> Result<ServerConfig, TransportError> {
    let certificates = identity
        .certificate_chain_der
        .iter()
        .cloned()
        .map(CertificateDer::from)
        .collect::<Vec<_>>();

    // Rustls' ring signing-key loader only borrows the DER during parsing.
    // Keep the sole temporary copy in `Zeroizing` so it is wiped as soon as
    // the opaque signing key has been constructed.
    let key_bytes = Zeroizing::new(identity.private_key_der().to_vec());
    let key_der = PrivateKeyDer::try_from(key_bytes.as_slice())
        .map_err(|error| TransportError::Other(format!("private key: {error:?}")))?;
    let signing_key = rustls::crypto::ring::sign::any_supported_type(&key_der)
        .map_err(|error| TransportError::Other(format!("server private key: {error}")))?;
    drop(key_der);
    drop(key_bytes);
    let certified_key = rustls::sign::CertifiedKey::new(certificates, signing_key);
    certified_key
        .keys_match()
        .map_err(|error| TransportError::Other(format!("server TLS identity: {error}")))?;

    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut rustls_cfg = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|error| TransportError::Other(format!("rustls: {error}")))?
        .with_no_client_auth()
        .with_cert_resolver(Arc::new(SingleCertificateResolver(Arc::new(certified_key))));
    rustls_cfg.alpn_protocols = vec![QUIC_ALPN_PROTOCOL.to_vec()];

    let quic_crypto = QuicServerConfig::try_from(rustls_cfg)
        .map_err(|error| TransportError::Other(format!("quic server cfg: {error}")))?;
    let mut server_cfg = ServerConfig::with_crypto(Arc::new(quic_crypto));
    let mut transport = quinn::TransportConfig::default();
    // Do NOT set max_concurrent_uni_streams(0) (friction-b regression).
    transport.max_concurrent_uni_streams(64u32.into());
    transport.max_concurrent_bidi_streams(64u32.into());
    server_cfg.transport_config(Arc::new(transport));
    Ok(server_cfg)
}

fn root_store_from_der(certificates: &[Vec<u8>]) -> Result<rustls::RootCertStore, TransportError> {
    let mut roots = rustls::RootCertStore::empty();
    for (index, certificate) in certificates.iter().enumerate() {
        roots
            .add(CertificateDer::from(certificate.clone()))
            .map_err(|error| {
                TransportError::Other(format!("invalid trust certificate {index}: {error}"))
            })?;
    }
    Ok(roots)
}

fn wrap_client_config(rustls_cfg: rustls::ClientConfig) -> Result<ClientConfig, TransportError> {
    let quic_cfg = QuicClientConfig::try_from(rustls_cfg)
        .map_err(|error| TransportError::Other(format!("quic client cfg: {error}")))?;
    let mut client_cfg = ClientConfig::new(Arc::new(quic_cfg));
    let mut transport = quinn::TransportConfig::default();
    transport.max_concurrent_uni_streams(64u32.into());
    transport.max_concurrent_bidi_streams(64u32.into());
    client_cfg.transport_config(Arc::new(transport));
    Ok(client_cfg)
}

fn finish_client_config(
    mut rustls_cfg: rustls::ClientConfig,
) -> Result<ClientConfig, TransportError> {
    rustls_cfg.alpn_protocols = vec![QUIC_ALPN_PROTOCOL.to_vec()];
    wrap_client_config(rustls_cfg)
}

/// Build the production client config. Verifies server certs against the
/// Mozilla WebPKI root store. Returns an error if the rustls builder
/// cannot resolve a default crypto provider.
fn make_client_config() -> Result<ClientConfig, TransportError> {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());

    let rustls_cfg = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|e| TransportError::Other(format!("rustls: {e}")))?
    .with_root_certificates(roots)
    .with_no_client_auth();

    tracing::info!(
        target: "acacia_net",
        "quic client config: verifier=webpki-roots (production)"
    );

    finish_client_config(rustls_cfg)
}

fn make_rustls_client_config_with_trust(
    trust: &QuicClientTrust,
) -> Result<rustls::ClientConfig, TransportError> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let builder = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|error| TransportError::Other(format!("rustls: {error}")))?;

    let rustls_cfg = match &trust.roots {
        QuicTrustRoots::WebPki => {
            let mut roots = rustls::RootCertStore::empty();
            roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
            tracing::info!(
                target: "acacia_net",
                server_name = %trust.server_name,
                "quic client config: verifier=webpki-roots"
            );
            builder.with_root_certificates(roots).with_no_client_auth()
        }
        QuicTrustRoots::Custom(certificates) => {
            let roots = root_store_from_der(certificates)?;
            tracing::info!(
                target: "acacia_net",
                server_name = %trust.server_name,
                roots = certificates.len(),
                "quic client config: verifier=custom-roots"
            );
            builder.with_root_certificates(roots).with_no_client_auth()
        }
        QuicTrustRoots::PinnedCertificate(certificate) => {
            let roots = root_store_from_der(std::slice::from_ref(certificate))?;
            let verifier = rustls::client::WebPkiServerVerifier::builder_with_provider(
                Arc::new(roots),
                provider,
            )
            .build()
            .map_err(|error| TransportError::Other(format!("pinned verifier: {error}")))?;
            tracing::info!(
                target: "acacia_net",
                server_name = %trust.server_name,
                "quic client config: verifier=exact-certificate-pin"
            );
            builder
                .dangerous()
                .with_custom_certificate_verifier(Arc::new(PinnedCertificateVerifier {
                    expected_certificate_der: certificate.clone(),
                    inner: verifier,
                }))
                .with_no_client_auth()
        }
    };

    Ok(rustls_cfg)
}

fn make_client_config_with_trust(trust: &QuicClientTrust) -> Result<ClientConfig, TransportError> {
    finish_client_config(make_rustls_client_config_with_trust(trust)?)
}

/// Build a client config that trusts any server cert. **Insecure.** Gated
/// behind the `insecure-skip-verify` feature so production cdylibs never
/// link it.
#[cfg(any(test, feature = "insecure-skip-verify"))]
fn make_client_config_insecure() -> Result<ClientConfig, TransportError> {
    let rustls_cfg = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|e| TransportError::Other(format!("rustls: {e}")))?
    .dangerous()
    .with_custom_certificate_verifier(Arc::new(NoVerify::new()))
    .with_no_client_auth();

    tracing::warn!(
        target: "acacia_net",
        "quic client config: verifier=NoVerify (INSECURE; do not ship)"
    );

    finish_client_config(rustls_cfg)
}

// ---------------------------------------------------------------------------
// Per-connection send commands
// ---------------------------------------------------------------------------

struct ByteBudget {
    capacity: usize,
    available: Arc<Semaphore>,
}

impl ByteBudget {
    fn new(capacity: usize) -> Arc<Self> {
        Arc::new(Self {
            capacity,
            available: Arc::new(Semaphore::new(capacity)),
        })
    }

    fn try_reserve(self: &Arc<Self>, bytes: usize) -> Option<ByteReservation> {
        if bytes > self.capacity {
            return None;
        }
        let permits = u32::try_from(bytes).ok()?;
        let permit = self
            .available
            .clone()
            .try_acquire_many_owned(permits)
            .ok()?;
        Some(ByteReservation { _permit: permit })
    }

    async fn reserve(self: &Arc<Self>, bytes: usize) -> Option<ByteReservation> {
        if bytes > self.capacity {
            return None;
        }
        let permits = u32::try_from(bytes).ok()?;
        let permit = self
            .available
            .clone()
            .acquire_many_owned(permits)
            .await
            .ok()?;
        Some(ByteReservation { _permit: permit })
    }

    #[cfg(test)]
    fn reserved_bytes(&self) -> usize {
        self.capacity - self.available.available_permits()
    }
}

struct ByteReservation {
    _permit: OwnedSemaphorePermit,
}

struct SendCmd {
    channel: ChannelKind,
    payload: Bytes,
    _reservation: ByteReservation,
}

struct ConnectionSender {
    commands: FlumeSender<SendCmd>,
    byte_budget: Arc<ByteBudget>,
    shutdown: watch::Sender<bool>,
    authenticated: Arc<AtomicBool>,
    driver_finished: Option<mpsc::Receiver<()>>,
}

impl Drop for ConnectionSender {
    fn drop(&mut self) {
        self.shutdown.send_replace(true);
    }
}

struct DriverCompletionGuard(Option<mpsc::Sender<()>>);

impl Drop for DriverCompletionGuard {
    fn drop(&mut self) {
        if let Some(finished) = self.0.take() {
            let _ = finished.send(());
        }
    }
}

fn shutdown_runtime_until(runtime: Runtime, deadline: Instant) {
    let (runtime_tx, runtime_rx) = mpsc::sync_channel::<Runtime>(1);
    let (finished_tx, finished_rx) = mpsc::channel();
    let worker = match std::thread::Builder::new()
        .name("Acacia QUIC shutdown".to_string())
        .spawn(move || {
            let Ok(runtime) = runtime_rx.recv() else {
                return;
            };
            runtime.shutdown_timeout(deadline.saturating_duration_since(Instant::now()));
            let _ = finished_tx.send(());
        }) {
        Ok(worker) => worker,
        Err(error) => {
            tracing::warn!(%error, "failed to start dedicated QUIC shutdown thread");
            runtime.shutdown_background();
            return;
        }
    };

    if let Err(error) = runtime_tx.send(runtime) {
        tracing::warn!("dedicated QUIC shutdown thread stopped before receiving the runtime");
        error.0.shutdown_background();
        let _ = worker.join();
        return;
    }

    match finished_rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        Ok(()) => {
            if worker.join().is_err() {
                tracing::warn!("dedicated QUIC shutdown thread panicked");
            }
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            let _ = worker.join();
            tracing::warn!("dedicated QUIC shutdown thread stopped without completion");
        }
        Err(mpsc::RecvTimeoutError::Timeout) => {
            tracing::warn!("QUIC runtime exceeded the shared shutdown deadline");
        }
    }
}

struct AuthVerificationRequest {
    authenticator: Arc<dyn AuthHandler>,
    addr: SocketAddr,
    ticket: Zeroizing<Vec<u8>>,
    result: oneshot::Sender<AuthResult>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AuthVerifierSubmitError {
    Saturated,
    Unavailable,
}

impl std::fmt::Display for AuthVerifierSubmitError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Saturated => "authentication verifier capacity reached",
            Self::Unavailable => "authentication verifier pool unavailable",
        })
    }
}

#[derive(Clone)]
struct AuthVerifierPool {
    requests: mpsc::SyncSender<AuthVerificationRequest>,
    #[cfg(test)]
    started_workers: Arc<AtomicUsize>,
}

impl AuthVerifierPool {
    fn new(worker_count: usize, queue_capacity: usize, thread_name: &str) -> Result<Self, String> {
        if worker_count == 0 || queue_capacity == 0 {
            return Err("authentication verifier limits must be non-zero".to_string());
        }

        let (requests, request_rx) = mpsc::sync_channel(queue_capacity);
        let request_rx = Arc::new(Mutex::new(request_rx));
        #[cfg(test)]
        let started_workers = Arc::new(AtomicUsize::new(0));
        for index in 0..worker_count {
            let request_rx = request_rx.clone();
            #[cfg(test)]
            let worker_counter = started_workers.clone();
            std::thread::Builder::new()
                .name(format!("{thread_name} {index}"))
                .spawn(move || {
                    #[cfg(test)]
                    worker_counter.fetch_add(1, Ordering::Release);
                    loop {
                        let request = request_rx
                            .lock()
                            .unwrap_or_else(|error| error.into_inner())
                            .recv();
                        let Ok(request): Result<AuthVerificationRequest, _> = request else {
                            return;
                        };
                        if request.result.is_closed() {
                            continue;
                        }
                        let result = request
                            .authenticator
                            .authorize(request.addr, request.ticket.as_slice());
                        let _ = request.result.send(result);
                    }
                })
                .map_err(|error| format!("start authentication verifier worker: {error}"))?;
        }

        Ok(Self {
            requests,
            #[cfg(test)]
            started_workers,
        })
    }

    fn submit(
        &self,
        authenticator: Arc<dyn AuthHandler>,
        addr: SocketAddr,
        ticket: Zeroizing<Vec<u8>>,
    ) -> Result<oneshot::Receiver<AuthResult>, AuthVerifierSubmitError> {
        let (result, receiver) = oneshot::channel();
        let request = AuthVerificationRequest {
            authenticator,
            addr,
            ticket,
            result,
        };
        match self.requests.try_send(request) {
            Ok(()) => Ok(receiver),
            Err(mpsc::TrySendError::Full(_)) => Err(AuthVerifierSubmitError::Saturated),
            Err(mpsc::TrySendError::Disconnected(_)) => Err(AuthVerifierSubmitError::Unavailable),
        }
    }

    #[cfg(test)]
    fn started_workers(&self) -> usize {
        self.started_workers.load(Ordering::Acquire)
    }
}

fn process_auth_verifier_pool() -> Result<AuthVerifierPool, String> {
    static POOL: OnceLock<Result<AuthVerifierPool, String>> = OnceLock::new();
    POOL.get_or_init(|| {
        AuthVerifierPool::new(
            AUTH_VERIFIER_WORKERS,
            AUTH_VERIFIER_QUEUE_CAPACITY,
            "Acacia auth verifier",
        )
    })
    .clone()
}

struct AcceptedConnection {
    sender: ConnectionSender,
    client_data: ClientData,
    _publication_permit: OwnedSemaphorePermit,
}

struct QueuedInboundEvent {
    event: TransportEvent<QuicConnId>,
    _reservation: Option<ByteReservation>,
    accepted: Option<AcceptedConnection>,
}

impl QueuedInboundEvent {
    fn lifecycle(event: TransportEvent<QuicConnId>) -> Self {
        Self {
            event,
            _reservation: None,
            accepted: None,
        }
    }

    fn accepted(
        conn: QuicConnId,
        addr: SocketAddr,
        sender: ConnectionSender,
        client_data: ClientData,
        publication_permit: OwnedSemaphorePermit,
    ) -> Self {
        Self {
            event: TransportEvent::Connected { conn, addr },
            _reservation: None,
            accepted: Some(AcceptedConnection {
                sender,
                client_data,
                _publication_permit: publication_permit,
            }),
        }
    }
}

/// W10 M3: shared "last warned" timestamp per connection. Drivers and
/// stream readers clone the `Arc` so all overflow logs against a single
/// connection share a single rate-limit window.
type LastWarn = Arc<Mutex<Option<Instant>>>;

fn take_warning_slot(last_warn: &LastWarn, interval: std::time::Duration) -> bool {
    let mut guard = last_warn.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    let should_warn = match *guard {
        None => true,
        Some(t) => now.duration_since(t) >= interval,
    };
    if should_warn {
        *guard = Some(now);
    }
    should_warn
}

async fn wait_for_shutdown(shutdown: &mut watch::Receiver<bool>) {
    if *shutdown.borrow_and_update() {
        return;
    }
    loop {
        if shutdown.changed().await.is_err() || *shutdown.borrow_and_update() {
            return;
        }
    }
}

fn warn_inbound_overflow(last_warn: &LastWarn, conn_id: QuicConnId, reason: &'static str) {
    if take_warning_slot(last_warn, INBOUND_OVERFLOW_WARN_INTERVAL) {
        tracing::warn!(
            target: "acacia_net::transport",
            conn = conn_id,
            reason,
            "inbound queue saturated, dropping frame"
        );
    }
}

/// Datagram path: reserve nonblocking against the transport-wide byte
/// budget, then enqueue. Datagram loss is an expected overload response.
fn try_send_received(
    tx: &FlumeSender<QueuedInboundEvent>,
    inbound_byte_budget: &Arc<ByteBudget>,
    conn_id: QuicConnId,
    last_warn: &LastWarn,
    ev: TransportEvent<QuicConnId>,
) -> bool {
    let payload_bytes = match &ev {
        TransportEvent::Received { bytes, .. } => bytes.len(),
        _ => 0,
    };
    let Some(reservation) = inbound_byte_budget.try_reserve(payload_bytes) else {
        warn_inbound_overflow(last_warn, conn_id, "byte budget exhausted");
        return true;
    };
    try_send_received_reserved(tx, conn_id, last_warn, ev, reservation)
}

/// Stream path: the caller acquires the byte reservation from the frame
/// length before allocating or reading the body. Queue failure drops the
/// event and releases the reservation through RAII.
fn try_send_received_reserved(
    tx: &FlumeSender<QueuedInboundEvent>,
    conn_id: QuicConnId,
    last_warn: &LastWarn,
    ev: TransportEvent<QuicConnId>,
    reservation: ByteReservation,
) -> bool {
    match tx.try_send(QueuedInboundEvent {
        event: ev,
        _reservation: Some(reservation),
        accepted: None,
    }) {
        Ok(()) => true,
        Err(TrySendError::Disconnected(_)) => false,
        Err(TrySendError::Full(_)) => {
            warn_inbound_overflow(last_warn, conn_id, "event count limit reached");
            true
        }
    }
}

async fn authenticate_quic_client(
    connection: &quinn::Connection,
    credentials: &NetworkCredentials,
) -> Result<(), String> {
    tokio::time::timeout(AUTH_HANDSHAKE_TIMEOUT, async {
        let (mut send, mut receive) = connection
            .open_bi()
            .await
            .map_err(|error| format!("open authentication stream: {error}"))?;
        let ticket = credentials.as_join_ticket();
        let ticket_len = u16::try_from(ticket.len())
            .map_err(|_| "join ticket exceeds authentication frame length".to_string())?;
        let mut header = [0u8; AUTH_REQUEST_HEADER_BYTES];
        header[..4].copy_from_slice(&AUTH_PROTOCOL_MAGIC.to_be_bytes());
        header[4] = AUTH_PROTOCOL_VERSION;
        header[5] = JOIN_TICKET_CREDENTIAL_KIND;
        header[6..].copy_from_slice(&ticket_len.to_be_bytes());
        send.write_all(&header)
            .await
            .map_err(|error| format!("write authentication header: {error}"))?;
        send.write_all(ticket)
            .await
            .map_err(|error| format!("write join ticket: {error}"))?;
        send.finish()
            .map_err(|error| format!("finish authentication request: {error}"))?;

        let mut ack = [0u8; AUTH_ACK_BYTES];
        receive
            .read_exact(&mut ack)
            .await
            .map_err(|error| format!("read authentication response: {error}"))?;
        receive
            .read_to_end(0)
            .await
            .map_err(|error| format!("authentication response has trailing bytes: {error}"))?;
        if u32::from_be_bytes(ack[..4].try_into().expect("fixed auth ack")) != AUTH_PROTOCOL_MAGIC
            || ack[4] != AUTH_PROTOCOL_VERSION
        {
            return Err("invalid authentication response".into());
        }
        match ack[5] {
            AUTH_ACK_ACCEPTED => Ok(()),
            AUTH_ACK_REJECTED => Err("authentication rejected".into()),
            _ => Err("invalid authentication response status".into()),
        }
    })
    .await
    .map_err(|_| "authentication timed out".to_string())?
}

async fn authenticate_quic_server(
    connection: &quinn::Connection,
    addr: SocketAddr,
    authenticator: &Arc<dyn AuthHandler>,
    verifier_pool: &AuthVerifierPool,
) -> Result<crate::core::auth::ClientData, String> {
    tokio::time::timeout(AUTH_HANDSHAKE_TIMEOUT, async {
        let (mut send, mut receive) = connection
            .accept_bi()
            .await
            .map_err(|error| format!("accept authentication stream: {error}"))?;
        let mut header = [0u8; AUTH_REQUEST_HEADER_BYTES];
        receive
            .read_exact(&mut header)
            .await
            .map_err(|error| format!("read authentication header: {error}"))?;
        if u32::from_be_bytes(header[..4].try_into().expect("fixed auth header"))
            != AUTH_PROTOCOL_MAGIC
            || header[4] != AUTH_PROTOCOL_VERSION
            || header[5] != JOIN_TICKET_CREDENTIAL_KIND
        {
            let _ = write_auth_ack(&mut send, AUTH_ACK_REJECTED).await;
            return Err("invalid authentication request".into());
        }
        let ticket_len = u16::from_be_bytes([header[6], header[7]]) as usize;
        if !(crate::core::join_ticket::MIN_JOIN_TICKET_BYTES
            ..=crate::core::join_ticket::MAX_JOIN_TICKET_BYTES)
            .contains(&ticket_len)
        {
            let _ = write_auth_ack(&mut send, AUTH_ACK_REJECTED).await;
            return Err("invalid join-ticket length".into());
        }
        let mut ticket = zeroize::Zeroizing::new(vec![0u8; ticket_len]);
        receive
            .read_exact(ticket.as_mut_slice())
            .await
            .map_err(|error| format!("read join ticket: {error}"))?;
        receive
            .read_to_end(0)
            .await
            .map_err(|error| format!("authentication request has trailing bytes: {error}"))?;
        // Synchronous user verification runs on one process-wide fixed pool.
        // The callback itself is non-cancellable, but stuck callbacks, queued
        // ticket memory, and worker count remain bounded across every
        // transport and restart. A timed-out queued request is skipped before
        // user code when a worker eventually reaches it.
        let auth_result = verifier_pool
            .submit(authenticator.clone(), addr, ticket)
            .map_err(|error| error.to_string())?
            .await
            .map_err(|_| "authentication verifier result was cancelled".to_string())?;
        match auth_result {
            AuthResult::Accept(client_data) => {
                write_auth_ack(&mut send, AUTH_ACK_ACCEPTED).await?;
                Ok(client_data)
            }
            AuthResult::Reject(reason) => {
                let _ = write_auth_ack(&mut send, AUTH_ACK_REJECTED).await;
                Err(reason.0)
            }
        }
    })
    .await
    .map_err(|_| "authentication timed out".to_string())?
}

async fn write_auth_ack(send: &mut quinn::SendStream, status: u8) -> Result<(), String> {
    let mut ack = [0u8; AUTH_ACK_BYTES];
    ack[..4].copy_from_slice(&AUTH_PROTOCOL_MAGIC.to_be_bytes());
    ack[4] = AUTH_PROTOCOL_VERSION;
    ack[5] = status;
    send.write_all(&ack)
        .await
        .map_err(|error| format!("write authentication response: {error}"))?;
    send.finish()
        .map_err(|error| format!("finish authentication response: {error}"))
}

async fn resolve_auth_rejection_reason(
    connection: &quinn::Connection,
    fallback: &str,
) -> Option<String> {
    match tokio::time::timeout(Duration::from_secs(1), connection.closed()).await {
        Ok(quinn::ConnectionError::ApplicationClosed(close))
            if u64::from(close.error_code) == 1 =>
        {
            Some(truncate_reason(&close.reason))
        }
        _ if fallback == "authentication rejected" => Some(fallback.to_string()),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Public transport handle
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
struct ServerAdmissionLimits {
    pending_handshakes: usize,
    active_connections: usize,
    sender_queue: usize,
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
    runtime: Option<Runtime>,
    endpoint: Endpoint,
    inbound_rx: Receiver<QueuedInboundEvent>,
    inbound_tx: FlumeSender<QueuedInboundEvent>,
    inbound_byte_budget: Arc<ByteBudget>,
    /// Per-connection send command channels.
    senders: HashMap<QuicConnId, ConnectionSender>,
    /// Completion latches retained after nonblocking disconnect so transport
    /// teardown can give the corresponding drivers one bounded grace window.
    retiring_drivers: Vec<mpsc::Receiver<()>>,
    /// Validated server-side identity metadata awaiting transfer into the
    /// engine connection-id namespace. Entries are consumed exactly once by
    /// the runtime when it handles the corresponding Connected event.
    authenticated_clients: HashMap<QuicConnId, ClientData>,
    /// Server-side auth handler. Consulted by the acceptor task on every
    /// incoming connection. `Reject` closes the connection before any
    /// `Connected` event is emitted.
    auth_handler: Option<Arc<dyn AuthHandler>>,
    /// Client credential presented on the first bidirectional stream after
    /// TLS. Servers never retain a credential.
    client_credentials: Option<NetworkCredentials>,
    /// Explicit TLS name selected by the safe client trust API. Raw Quinn
    /// configurations and the secure default use the peer IP address.
    server_name: Option<String>,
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
    /// [`super::TransportConfig::Quic`].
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

    fn listen_with_config_and_limits(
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

    fn listen_with_config_limits_and_verifier(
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

    pub(super) fn client_with_credentials_for_peer(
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

    pub(super) fn client_with_trust_and_credentials_for_peer(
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
    pub(super) fn client_with_insecure_verifier_and_credentials_for_peer(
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

    pub(super) fn client_with_config_and_credentials_for_peer(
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

    fn client_with_config_and_server_name_and_credentials(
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

    /// Locally-bound socket address.
    pub fn local_addr(&self) -> Result<SocketAddr, TransportError> {
        self.endpoint
            .local_addr()
            .map_err(|e| TransportError::Other(format!("local_addr: {e}")))
    }

    pub(crate) fn take_client_data(&mut self, conn: QuicConnId) -> Option<ClientData> {
        self.authenticated_clients.remove(&conn)
    }

    fn runtime(&self) -> &Runtime {
        self.runtime
            .as_ref()
            .expect("QUIC runtime is available before transport teardown")
    }

    fn retire_sender(&mut self, mut sender: ConnectionSender) {
        sender.shutdown.send_replace(true);
        if let Some(driver_finished) = sender.driver_finished.take() {
            self.retiring_drivers.push(driver_finished);
        }
    }

    fn retire_connection(&mut self, conn: QuicConnId) {
        if let Some(sender) = self.senders.remove(&conn) {
            self.retire_sender(sender);
        }
    }

    fn reap_retiring_drivers(&mut self) {
        self.retiring_drivers.retain(|driver_finished| {
            matches!(driver_finished.try_recv(), Err(mpsc::TryRecvError::Empty))
        });
    }

    fn wait_for_retiring_drivers(&mut self, deadline: Instant) {
        let drivers = std::mem::take(&mut self.retiring_drivers);
        let driver_count = drivers.len();
        if driver_count == 0 {
            return;
        }

        for (index, driver_finished) in drivers.into_iter().enumerate() {
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                tracing::warn!(
                    pending = driver_count - index,
                    "QUIC connection drivers exceeded the shared shutdown deadline"
                );
                return;
            };
            match driver_finished.recv_timeout(remaining) {
                Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    tracing::warn!(
                        pending = driver_count - index,
                        "QUIC connection drivers exceeded the shared shutdown deadline"
                    );
                    return;
                }
            }
        }
    }

    /// Initiate an outbound connection. Returns the local `QuicConnId`.
    fn do_connect(&mut self, peer: SocketAddr) -> Result<QuicConnId, TransportError> {
        let credentials = self.client_credentials.clone().ok_or_else(|| {
            TransportError::Other(
                "QUIC client credentials required; configure an explicit join ticket".into(),
            )
        })?;
        let conn_id = next_conn_id();
        let endpoint = self.endpoint.clone();
        let inbound_tx = self.inbound_tx.clone();
        let inbound_byte_budget = self.inbound_byte_budget.clone();
        let server_name = self
            .server_name
            .clone()
            .unwrap_or_else(|| peer.ip().to_string());
        let (cmd_tx, cmd_rx) = flume::bounded::<SendCmd>(1024);
        let (shutdown, _) = watch::channel(false);
        let (driver_finished_tx, driver_finished_rx) = mpsc::channel();
        let authenticated = Arc::new(AtomicBool::new(false));
        self.senders.insert(
            conn_id,
            ConnectionSender {
                commands: cmd_tx,
                byte_budget: ByteBudget::new(OUTBOUND_BYTE_BUDGET_PER_CONNECTION),
                shutdown: shutdown.clone(),
                authenticated: authenticated.clone(),
                driver_finished: Some(driver_finished_rx),
            },
        );

        self.runtime().spawn(async move {
            let _driver_completion = DriverCompletionGuard(Some(driver_finished_tx));
            let connecting = match endpoint.connect(peer, &server_name) {
                Ok(connecting) => connecting,
                Err(e) => {
                    let _ = inbound_tx
                        .send_async(QueuedInboundEvent::lifecycle(
                            TransportEvent::Disconnected {
                                conn: conn_id,
                                reason: DisconnectReason::Lost(format!("connect error: {e}")),
                            },
                        ))
                        .await;
                    return;
                }
            };
            let mut shutdown_rx = shutdown.subscribe();
            let conn = tokio::select! {
                biased;
                _ = wait_for_shutdown(&mut shutdown_rx) => {
                    let _ = inbound_tx
                        .send_async(QueuedInboundEvent::lifecycle(
                            TransportEvent::Disconnected {
                                conn: conn_id,
                                reason: DisconnectReason::LocalClose,
                            },
                        ))
                        .await;
                    return;
                }
                result = connecting => match result {
                    Ok(conn) => conn,
                    Err(e) => {
                        let _ = inbound_tx
                            .send_async(QueuedInboundEvent::lifecycle(
                                TransportEvent::Disconnected {
                                    conn: conn_id,
                                    reason: DisconnectReason::Lost(format!(
                                        "connect failed: {e}"
                                    )),
                                },
                            ))
                            .await;
                        return;
                    }
                }
            };
            let auth_result = tokio::select! {
                biased;
                _ = wait_for_shutdown(&mut shutdown_rx) => {
                    conn.close(0u32.into(), b"local close");
                    let _ = inbound_tx
                        .send_async(QueuedInboundEvent::lifecycle(
                            TransportEvent::Disconnected {
                                conn: conn_id,
                                reason: DisconnectReason::LocalClose,
                            },
                        ))
                        .await;
                    return;
                }
                result = authenticate_quic_client(&conn, &credentials) => result,
            };
            if let Err(error) = auth_result {
                let reason = match resolve_auth_rejection_reason(&conn, &error).await {
                    Some(reason) => DisconnectReason::AuthRejected(reason),
                    None => DisconnectReason::Lost(error),
                };
                conn.close(0u32.into(), b"authentication failed");
                let _ = inbound_tx
                    .send_async(QueuedInboundEvent::lifecycle(
                        TransportEvent::Disconnected {
                            conn: conn_id,
                            reason,
                        },
                    ))
                    .await;
                return;
            }
            authenticated.store(true, Ordering::Release);
            if inbound_tx
                .send_async(QueuedInboundEvent::lifecycle(TransportEvent::Connected {
                    conn: conn_id,
                    addr: peer,
                }))
                .await
                .is_err()
            {
                conn.close(0u32.into(), b"client transport stopped");
                return;
            }
            drive_connection(
                conn_id,
                conn,
                cmd_rx,
                inbound_tx,
                inbound_byte_budget,
                shutdown,
            )
            .await;
        });

        Ok(conn_id)
    }

    fn spawn_acceptor(
        &mut self,
        admission_limits: ServerAdmissionLimits,
        verifier_pool: AuthVerifierPool,
    ) {
        let endpoint = self.endpoint.clone();
        let inbound_tx = self.inbound_tx.clone();
        let inbound_byte_budget = self.inbound_byte_budget.clone();
        let auth = self
            .auth_handler
            .clone()
            .expect("server transport construction requires an authenticator");
        let pending_handshakes = Arc::new(Semaphore::new(admission_limits.pending_handshakes));
        let active_connections = Arc::new(Semaphore::new(admission_limits.active_connections));
        let admission_last_warn: LastWarn = Arc::new(Mutex::new(None));
        let accepted_publications = Arc::new(Semaphore::new(admission_limits.sender_queue));

        self.runtime().spawn(async move {
            loop {
                let incoming = match endpoint.accept().await {
                    Some(i) => i,
                    None => break,
                };
                let pending_permit = match pending_handshakes.clone().try_acquire_owned() {
                    Ok(permit) => permit,
                    Err(_) => {
                        if take_warning_slot(&admission_last_warn, ADMISSION_OVERFLOW_WARN_INTERVAL)
                        {
                            tracing::warn!(
                                target: "acacia_net::transport",
                                remote = %incoming.remote_address(),
                                limit = admission_limits.pending_handshakes,
                                "refusing QUIC connection: handshake capacity reached"
                            );
                        }
                        incoming.refuse();
                        continue;
                    }
                };
                let inbound_tx = inbound_tx.clone();
                let inbound_byte_budget = inbound_byte_budget.clone();
                let auth = auth.clone();
                let verifier_pool = verifier_pool.clone();
                let active_connections = active_connections.clone();
                let accepted_publications = accepted_publications.clone();
                let admission_last_warn = admission_last_warn.clone();
                tokio::spawn(async move {
                    match incoming.await {
                        Ok(conn) => {
                            let addr = conn.remote_address();
                            let active_permit = match active_connections.try_acquire_owned() {
                                Ok(permit) => permit,
                                Err(_) => {
                                    if take_warning_slot(
                                        &admission_last_warn,
                                        ADMISSION_OVERFLOW_WARN_INTERVAL,
                                    ) {
                                        tracing::warn!(
                                            target: "acacia_net::transport",
                                            remote = %addr,
                                            limit = admission_limits.active_connections,
                                            "closing QUIC connection: active capacity reached"
                                        );
                                    }
                                    conn.close(SERVER_BUSY_CLOSE_CODE.into(), SERVER_BUSY_REASON);
                                    return;
                                }
                            };
                            let client_data =
                                match authenticate_quic_server(&conn, addr, &auth, &verifier_pool)
                                    .await
                                {
                                    Ok(client_data) => client_data,
                                    Err(reason) => {
                                        let truncated = truncate_reason(reason.as_bytes());
                                        tracing::info!(
                                            target: "acacia_net",
                                            "auth rejected {}: {}",
                                            addr,
                                            truncated
                                        );
                                        conn.close(1u32.into(), truncated.as_bytes());
                                        return;
                                    }
                                };
                            // The handshake/admission permit covers TLS and
                            // the complete bounded application auth exchange.
                            drop(pending_permit);
                            let conn_id = next_conn_id();
                            let (cmd_tx, cmd_rx) = flume::bounded::<SendCmd>(1024);
                            let (shutdown, _) = watch::channel(false);
                            let (driver_finished_tx, driver_finished_rx) = mpsc::channel();
                            let _driver_completion =
                                DriverCompletionGuard(Some(driver_finished_tx));
                            let connection_sender = ConnectionSender {
                                commands: cmd_tx,
                                byte_budget: ByteBudget::new(OUTBOUND_BYTE_BUDGET_PER_CONNECTION),
                                shutdown: shutdown.clone(),
                                authenticated: Arc::new(AtomicBool::new(true)),
                                driver_finished: Some(driver_finished_rx),
                            };
                            let publication_permit = match accepted_publications.try_acquire_owned()
                            {
                                Ok(permit) => permit,
                                Err(_) => {
                                    if take_warning_slot(
                                        &admission_last_warn,
                                        ADMISSION_OVERFLOW_WARN_INTERVAL,
                                    ) {
                                        tracing::warn!(
                                            target: "acacia_net::transport",
                                            remote = %addr,
                                            limit = admission_limits.sender_queue,
                                            "closing QUIC connection: sender publication queue full"
                                        );
                                    }
                                    conn.close(SERVER_BUSY_CLOSE_CODE.into(), SERVER_BUSY_REASON);
                                    return;
                                }
                            };
                            if inbound_tx
                                .send_async(QueuedInboundEvent::accepted(
                                    conn_id,
                                    addr,
                                    connection_sender,
                                    client_data,
                                    publication_permit,
                                ))
                                .await
                                .is_err()
                            {
                                conn.close(0u32.into(), b"server transport stopped");
                                return;
                            }
                            drive_connection(
                                conn_id,
                                conn,
                                cmd_rx,
                                inbound_tx,
                                inbound_byte_budget,
                                shutdown,
                            )
                            .await;
                            drop(active_permit);
                        }
                        Err(e) => {
                            drop(pending_permit);
                            tracing::warn!("incoming handshake failed: {e}");
                        }
                    }
                });
            }
        });
    }
}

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
                self.authenticated_clients
                    .insert(*conn, accepted.client_data);
            }
            if let TransportEvent::Disconnected { conn, .. } = &ev {
                self.retire_connection(*conn);
            }
            ctx.push(ev);
            drop(_reservation);
        }
        self.reap_retiring_drivers();
    }

    fn send(
        &mut self,
        conn: Self::ConnectionId,
        channel: ChannelKind,
        payload: Bytes,
    ) -> Result<(), TransportError> {
        if payload.len() > MAX_FRAME_BYTES {
            return Err(TransportError::Other(format!(
                "QUIC payload {} bytes exceeds MAX_FRAME_BYTES ({MAX_FRAME_BYTES})",
                payload.len()
            )));
        }
        let sender = self.senders.get(&conn).ok_or_else(|| {
            TransportError::UnknownConnection(format!("quic conn {conn} not found"))
        })?;
        if !sender.authenticated.load(Ordering::Acquire) {
            return Err(TransportError::Other(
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

async fn drive_connection(
    conn_id: QuicConnId,
    conn: quinn::Connection,
    cmd_rx: Receiver<SendCmd>,
    inbound_tx: FlumeSender<QueuedInboundEvent>,
    inbound_byte_budget: Arc<ByteBudget>,
    shutdown: watch::Sender<bool>,
) {
    // W10 M3: shared per-connection last-warned timestamp. All stream
    // readers and the datagram path clone this `Arc` so overflow warnings
    // against this connection share one rate-limit window.
    let last_warn: LastWarn = Arc::new(Mutex::new(None));

    let reader_conn = conn.clone();
    let reader_tx = inbound_tx.clone();
    let reader_last_warn = last_warn.clone();
    let reader_byte_budget = inbound_byte_budget.clone();
    let reader_shutdown = shutdown.clone();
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
                            let tx = reader_tx.clone();
                            let lw = reader_last_warn.clone();
                            let budget = reader_byte_budget.clone();
                            let stream_shutdown = reader_shutdown.subscribe();
                            stream_readers.spawn(read_stream(conn_id, recv, ChannelKind::ReliableOrdered, tx, budget, stream_shutdown, lw));
                        }
                        Err(_) => break,
                    }
                }
                accept_uni = reader_conn.accept_uni() => {
                    match accept_uni {
                        Ok(recv) => {
                            let tx = reader_tx.clone();
                            let lw = reader_last_warn.clone();
                            let budget = reader_byte_budget.clone();
                            let stream_shutdown = reader_shutdown.subscribe();
                            stream_readers.spawn(read_stream(conn_id, recv, ChannelKind::ReliableUnordered, tx, budget, stream_shutdown, lw));
                        }
                        Err(_) => break,
                    }
                }
                dg = reader_conn.read_datagram() => {
                    match dg {
                        Ok(bytes) => {
                            // W10 M3: drop the datagram (and emit a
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
                    if let Some(s) = bi_send.as_mut() {
                        if let Err(e) = write_framed(s, &payload).await {
                            tracing::warn!("bi write failed: {e}");
                            bi_send = None;
                        }
                    }
                }
                ChannelKind::ReliableUnordered => match writer_conn.open_uni().await {
                    Ok(mut s) => {
                        if let Err(e) = write_framed(&mut s, &payload).await {
                            tracing::warn!("uni write failed: {e}");
                        } else {
                            let _ = s.finish();
                        }
                    }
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
                // W9 S-H5: cap the reject reason at 256 bytes. A hostile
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
    // W10 M3: bounded channel; use send_async so a backlogged engine
    // cannot block the tokio worker on the final Disconnected event.
    let _ = inbound_tx
        .send_async(QueuedInboundEvent::lifecycle(
            TransportEvent::Disconnected {
                conn: conn_id,
                reason,
            },
        ))
        .await;
}

async fn read_stream(
    conn_id: QuicConnId,
    mut recv: quinn::RecvStream,
    channel: ChannelKind,
    out: FlumeSender<QueuedInboundEvent>,
    inbound_byte_budget: Arc<ByteBudget>,
    mut shutdown: watch::Receiver<bool>,
    last_warn: LastWarn,
) {
    // Frames inside a stream are length-prefixed: u32 BE length then payload.
    // We enforce `MAX_FRAME_BYTES` as a per-frame ceiling: an attacker (or
    // any peer after handshake) framing a header that declares more than the
    // cap causes us to drop the stream before allocating the declared body
    // (B7 in W4.5 review). Once the length is validated, reserve from
    // the transport-wide byte budget before allocating or reading the body;
    // waiting here propagates QUIC stream flow control to the peer.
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
            reservation = inbound_byte_budget.reserve(len) => match reservation {
                Some(reservation) => reservation,
                None => return,
            }
        };
        let mut payload = vec![0u8; len];
        if let Err(error) = recv.read_exact(&mut payload).await {
            tracing::trace!("frame body read error: {error}");
            return;
        }
        if !try_send_received_reserved(
            &out,
            conn_id,
            &last_warn,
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

/// W9 S-H5: truncate a peer-supplied reason string to a safe upper bound.
///
/// QUIC v1 CONNECTION_CLOSE frames cap the reason at ~1200 bytes, but the
/// engine forwards the bytes unmodified into UI and logs. We cap at 256
/// bytes (the longest practical user-visible reason string) and append
/// the U+2026 "…" character on overflow. Non-UTF8 input falls back to a
/// fixed placeholder so log-injection has no surface.
pub(crate) const MAX_REJECT_REASON_BYTES: usize = 256;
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

async fn write_framed(
    send: &mut quinn::SendStream,
    payload: &[u8],
) -> Result<(), quinn::WriteError> {
    let length_prefix = (payload.len() as u32).to_be_bytes();
    send.write_all(&length_prefix).await?;
    send.write_all(payload).await
}

// ---------------------------------------------------------------------------
// W9 S-C1 regression: default client must not install `NoVerify`.
// ---------------------------------------------------------------------------

// W9 S-H5: regression tests for the reason-string truncation.
#[cfg(test)]
mod reason_truncate_tests {
    use super::*;

    #[test]
    fn short_reason_passes_through_unchanged() {
        let s = "session expired";
        let out = truncate_reason(s.as_bytes());
        assert_eq!(out, s);
    }

    #[test]
    fn long_reason_is_capped_with_ellipsis() {
        let s = "a".repeat(1024);
        let out = truncate_reason(s.as_bytes());
        // 256 chars + '…'
        assert!(out.ends_with('…'));
        // bytes_len(out) <= 256 + 3 (utf-8 of '…')
        assert!(out.len() <= MAX_REJECT_REASON_BYTES + 3);
    }

    #[test]
    fn multibyte_boundary_is_respected() {
        // Each '✓' is 3 bytes in UTF-8; 100 of them = 300 bytes,
        // exceeding the 256-byte cap. The truncation must land on a
        // char boundary, not split a multibyte scalar.
        let s = "✓".repeat(100);
        let out = truncate_reason(s.as_bytes());
        assert!(out.is_char_boundary(out.len()));
        assert!(out.ends_with('…'));
    }

    #[test]
    fn non_utf8_is_sanitised() {
        let bytes = [0xff, 0xfe, 0xfd, 0xfc];
        let out = truncate_reason(&bytes);
        assert_eq!(out, "<non-utf8 reject reason>");
    }
}

#[cfg(test)]
mod byte_budget_tests {
    use super::*;

    use std::time::Duration;

    const MIB: usize = 1024 * 1024;

    fn inert_client() -> QuicTransport {
        QuicTransport::client_with_credentials(
            NetworkCredentials::join_ticket(vec![0x5A; 93]).expect("bounded test credential"),
        )
        .expect("client transport")
    }

    #[test]
    fn large_outbound_commands_apply_backpressure_and_release_on_drop() {
        let mut transport = inert_client();
        let conn = 9001;
        let (commands, command_rx) = flume::bounded(4);
        let byte_budget = ByteBudget::new(OUTBOUND_BYTE_BUDGET_PER_CONNECTION);
        transport.senders.insert(
            conn,
            ConnectionSender {
                commands,
                byte_budget: byte_budget.clone(),
                shutdown: watch::channel(false).0,
                authenticated: Arc::new(AtomicBool::new(true)),
                driver_finished: None,
            },
        );

        transport
            .send(
                conn,
                ChannelKind::ReliableOrdered,
                Bytes::from(vec![0; 12 * MIB]),
            )
            .expect("first large command fits");
        assert_eq!(byte_budget.reserved_bytes(), 12 * MIB);

        let error = transport
            .send(
                conn,
                ChannelKind::ReliableOrdered,
                Bytes::from(vec![0; 8 * MIB]),
            )
            .expect_err("combined commands exceed per-connection budget");
        assert!(matches!(error, TransportError::Backpressure));
        assert_eq!(byte_budget.reserved_bytes(), 12 * MIB);

        drop(command_rx.try_recv().expect("queued command"));
        assert_eq!(byte_budget.reserved_bytes(), 0);
        transport
            .send(
                conn,
                ChannelKind::ReliableOrdered,
                Bytes::from(vec![0; 8 * MIB]),
            )
            .expect("released reservation can be reused");
        drop(command_rx.try_recv().expect("replacement command"));
        assert_eq!(byte_budget.reserved_bytes(), 0);
    }

    #[test]
    fn disconnect_is_nonblocking_when_command_queue_is_saturated() {
        let mut transport = inert_client();
        let conn = 9003;
        let (commands, command_rx) = flume::bounded(1);
        let byte_budget = ByteBudget::new(OUTBOUND_BYTE_BUDGET_PER_CONNECTION);
        let (shutdown, mut shutdown_rx) = watch::channel(false);
        let (driver_finished_tx, driver_finished_rx) = mpsc::channel();
        transport.senders.insert(
            conn,
            ConnectionSender {
                commands,
                byte_budget: byte_budget.clone(),
                shutdown,
                authenticated: Arc::new(AtomicBool::new(true)),
                driver_finished: Some(driver_finished_rx),
            },
        );
        transport
            .send(
                conn,
                ChannelKind::ReliableOrdered,
                Bytes::from(vec![0; MIB]),
            )
            .expect("fill one-slot command queue");

        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let handle = std::thread::spawn(move || {
            transport.disconnect(conn);
            let _ = done_tx.send(());
            transport
        });
        assert!(
            done_rx.recv_timeout(Duration::from_secs(1)).is_ok(),
            "disconnect blocked on a saturated command queue"
        );
        assert!(*shutdown_rx.borrow_and_update());

        let transport = handle.join().expect("disconnect thread");
        driver_finished_tx
            .send(())
            .expect("complete inert connection driver");
        drop(command_rx);
        assert_eq!(byte_budget.reserved_bytes(), 0);
        drop(transport);
    }

    #[test]
    fn transport_drop_is_nonblocking_when_command_queue_is_saturated() {
        let mut transport = inert_client();
        let conn = 9004;
        let (commands, command_rx) = flume::bounded(1);
        let byte_budget = ByteBudget::new(OUTBOUND_BYTE_BUDGET_PER_CONNECTION);
        let (driver_finished_tx, driver_finished_rx) = mpsc::channel();
        let mut stalled_driver_txs = vec![driver_finished_tx];
        transport.senders.insert(
            conn,
            ConnectionSender {
                commands,
                byte_budget: byte_budget.clone(),
                shutdown: watch::channel(false).0,
                authenticated: Arc::new(AtomicBool::new(true)),
                driver_finished: Some(driver_finished_rx),
            },
        );
        transport
            .send(
                conn,
                ChannelKind::ReliableOrdered,
                Bytes::from(vec![0; MIB]),
            )
            .expect("fill one-slot command queue");

        for extra_conn in [9005, 9006] {
            let (commands, _commands_rx) = flume::bounded(1);
            let (driver_finished_tx, driver_finished_rx) = mpsc::channel();
            stalled_driver_txs.push(driver_finished_tx);
            transport.senders.insert(
                extra_conn,
                ConnectionSender {
                    commands,
                    byte_budget: ByteBudget::new(OUTBOUND_BYTE_BUDGET_PER_CONNECTION),
                    shutdown: watch::channel(false).0,
                    authenticated: Arc::new(AtomicBool::new(true)),
                    driver_finished: Some(driver_finished_rx),
                },
            );
        }

        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let handle = std::thread::spawn(move || {
            drop(transport);
            let _ = done_tx.send(());
        });
        let finished_within_aggregate_deadline =
            done_rx.recv_timeout(Duration::from_millis(900)).is_ok();
        drop(stalled_driver_txs);
        handle.join().expect("drop thread");
        assert!(
            finished_within_aggregate_deadline,
            "transport drop multiplied the shared deadline across stalled drivers"
        );
        drop(command_rx);
        assert_eq!(byte_budget.reserved_bytes(), 0);
    }

    #[test]
    fn transport_drop_inside_unrelated_tokio_context_is_bounded() {
        let outer_runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("outer Tokio runtime");
        let started = Instant::now();

        outer_runtime.block_on(async {
            drop(inert_client());
        });

        assert!(
            started.elapsed() < Duration::from_millis(900),
            "dropping QUIC transport inside Tokio exceeded the shutdown bound"
        );
    }

    #[test]
    fn outbound_frame_larger_than_wire_limit_is_rejected_without_reservation() {
        let mut transport = inert_client();
        let conn = 9002;
        let (commands, _command_rx) = flume::bounded(1);
        let byte_budget = ByteBudget::new(OUTBOUND_BYTE_BUDGET_PER_CONNECTION);
        transport.senders.insert(
            conn,
            ConnectionSender {
                commands,
                byte_budget: byte_budget.clone(),
                shutdown: watch::channel(false).0,
                authenticated: Arc::new(AtomicBool::new(true)),
                driver_finished: None,
            },
        );

        let error = transport
            .send(
                conn,
                ChannelKind::ReliableOrdered,
                Bytes::from(vec![0; MAX_FRAME_BYTES + 1]),
            )
            .expect_err("oversized frame must fail");
        assert!(matches!(error, TransportError::Other(_)));
        assert_eq!(byte_budget.reserved_bytes(), 0);
    }

    #[test]
    fn inbound_reservation_is_released_when_poll_hands_event_to_engine() {
        let mut transport = inert_client();
        let payload = Bytes::from(vec![0; 8 * MIB]);
        let reservation = transport
            .inbound_byte_budget
            .try_reserve(payload.len())
            .expect("inbound reservation");
        assert!(
            transport
                .inbound_tx
                .try_send(QueuedInboundEvent {
                    event: TransportEvent::Received {
                        conn: 1,
                        channel: ChannelKind::ReliableOrdered,
                        bytes: payload,
                    },
                    _reservation: Some(reservation),
                    accepted: None,
                })
                .is_ok(),
            "queue inbound event"
        );
        assert_eq!(transport.inbound_byte_budget.reserved_bytes(), 8 * MIB);

        let mut events = Vec::new();
        transport.poll(&mut TransportContext::new(&mut events, Duration::ZERO));
        assert_eq!(events.len(), 1);
        assert_eq!(transport.inbound_byte_budget.reserved_bytes(), 0);
    }

    #[test]
    fn accepted_sender_and_principal_are_installed_before_connected_is_observable() {
        let mut transport = inert_client();
        let conn = 77;
        let addr = "127.0.0.1:7777".parse().unwrap();
        let (commands, _command_rx) = flume::bounded(1);
        let (shutdown, _shutdown_rx) = watch::channel(false);
        let publication_budget = Arc::new(Semaphore::new(1));
        let publication_permit = publication_budget
            .clone()
            .try_acquire_owned()
            .expect("publication permit");
        let expected = ClientData::default();
        assert!(
            transport
                .inbound_tx
                .try_send(QueuedInboundEvent::accepted(
                    conn,
                    addr,
                    ConnectionSender {
                        commands,
                        byte_budget: ByteBudget::new(1024),
                        shutdown,
                        authenticated: Arc::new(AtomicBool::new(true)),
                        driver_finished: None,
                    },
                    expected.clone(),
                    publication_permit,
                ))
                .is_ok(),
            "accepted publication"
        );
        assert_eq!(publication_budget.available_permits(), 0);

        let mut events = Vec::new();
        transport.poll(&mut TransportContext::new(&mut events, Duration::ZERO));

        assert!(transport.senders.contains_key(&conn));
        assert_eq!(
            transport
                .take_client_data(conn)
                .expect("authenticated principal")
                .join_ticket,
            expected.join_ticket
        );
        assert!(matches!(
            events.as_slice(),
            [TransportEvent::Connected {
                conn: event_conn,
                addr: event_addr,
            }] if *event_conn == conn && *event_addr == addr
        ));
        assert_eq!(publication_budget.available_permits(), 1);
    }

    #[test]
    fn datagram_is_dropped_nonblocking_when_inbound_byte_budget_is_full() {
        let transport = inert_client();
        let held = transport
            .inbound_byte_budget
            .try_reserve(INBOUND_QUEUE_BYTE_BUDGET)
            .expect("fill inbound budget");
        let last_warn: LastWarn = Arc::new(Mutex::new(None));

        assert!(try_send_received(
            &transport.inbound_tx,
            &transport.inbound_byte_budget,
            1,
            &last_warn,
            TransportEvent::Received {
                conn: 1,
                channel: ChannelKind::Unreliable,
                bytes: Bytes::from_static(b"dropped"),
            },
        ));
        assert!(transport.inbound_rx.is_empty());
        drop(held);
        assert_eq!(transport.inbound_byte_budget.reserved_bytes(), 0);
    }

    #[tokio::test]
    async fn stream_reservation_waits_for_inbound_capacity() {
        let budget = ByteBudget::new(4);
        let held = budget.try_reserve(4).expect("fill budget");
        let waiter_budget = budget.clone();
        let waiter = tokio::spawn(async move { waiter_budget.reserve(1).await });

        tokio::task::yield_now().await;
        assert!(
            !waiter.is_finished(),
            "stream reservation must backpressure"
        );
        drop(held);
        let reservation = waiter
            .await
            .expect("waiter task")
            .expect("reservation after release");
        assert_eq!(budget.reserved_bytes(), 1);
        drop(reservation);
        assert_eq!(budget.reserved_bytes(), 0);
    }
}

#[cfg(test)]
mod cert_verifier_tests {
    use super::*;

    use crate::core::auth::{ClientData, RejectReason};
    use crate::core::join_ticket::JoinTicketIdentity;
    use crate::core::transport::{ActiveTransport, EndpointFactory, EndpointMode, TransportChoice};

    use std::time::{Duration, Instant};

    const TEST_TOKEN: [u8; crate::core::join_ticket::MIN_JOIN_TICKET_BYTES] =
        [0xA5; crate::core::join_ticket::MIN_JOIN_TICKET_BYTES];

    struct ExactTokenAuthenticator;

    struct SaturatingAuthenticator {
        invocations: Arc<AtomicUsize>,
        entered: mpsc::Sender<()>,
        release: Mutex<mpsc::Receiver<()>>,
    }

    fn expected_client_data() -> ClientData {
        ClientData {
            join_ticket: Some(JoinTicketIdentity {
                nonce: [0x11; 16],
                subject: [0x22; 16],
                issued_at: 100,
                expires_at: 200,
                claims: vec![1, 2, 3, 4],
            }),
        }
    }

    impl AuthHandler for ExactTokenAuthenticator {
        fn authorize(&self, _addr: SocketAddr, token: &[u8]) -> AuthResult {
            if token == TEST_TOKEN {
                AuthResult::Accept(expected_client_data())
            } else {
                AuthResult::Reject(RejectReason::new("invalid test credential"))
            }
        }
    }

    impl AuthHandler for SaturatingAuthenticator {
        fn authorize(&self, _addr: SocketAddr, _token: &[u8]) -> AuthResult {
            self.invocations.fetch_add(1, Ordering::Relaxed);
            let _ = self.entered.send(());
            let _ = self
                .release
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .recv();
            AuthResult::Reject(RejectReason::new("saturated verifier released"))
        }
    }

    fn test_authenticator() -> Arc<dyn AuthHandler> {
        Arc::new(ExactTokenAuthenticator)
    }

    fn test_credentials() -> NetworkCredentials {
        NetworkCredentials::join_ticket(TEST_TOKEN.to_vec()).expect("test credentials")
    }

    fn invalid_test_credentials() -> NetworkCredentials {
        NetworkCredentials::join_ticket(vec![0xA6; TEST_TOKEN.len()])
            .expect("invalid test credentials still have a bounded envelope")
    }

    fn local_client(trust: &QuicClientTrust) -> QuicTransport {
        QuicTransport::client_with_trust_and_credentials(trust, test_credentials())
            .expect("authenticated client")
    }

    fn raw_tls_connection(
        address: SocketAddr,
        trust: &QuicClientTrust,
    ) -> (Runtime, Endpoint, quinn::Connection) {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("raw client runtime");
        let bind_ip = if address.is_ipv4() {
            IpAddr::V4(Ipv4Addr::UNSPECIFIED)
        } else {
            IpAddr::V6(Ipv6Addr::UNSPECIFIED)
        };
        let mut endpoint = {
            let _guard = runtime.enter();
            Endpoint::client(SocketAddr::new(bind_ip, 0)).expect("raw client endpoint")
        };
        endpoint.set_default_client_config(
            make_client_config_with_trust(trust).expect("raw client TLS config"),
        );
        let connection = runtime.block_on(async {
            endpoint
                .connect(address, trust.server_name())
                .expect("raw client connect issue")
                .await
                .expect("raw client TLS handshake")
        });
        (runtime, endpoint, connection)
    }

    fn poll_events(transport: &mut QuicTransport) -> Vec<TransportEvent<QuicConnId>> {
        let mut events = Vec::new();
        transport.poll(&mut TransportContext::new(&mut events, Duration::ZERO));
        events
    }

    fn run_handshake(mut server: QuicTransport, mut client: QuicTransport) -> bool {
        let server_addr = server.local_addr().expect("server local address");
        client.connect(server_addr).expect("connect issue");
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            let mut client_events = Vec::new();
            client.poll(&mut TransportContext::new(
                &mut client_events,
                Duration::ZERO,
            ));
            for event in client_events {
                match event {
                    TransportEvent::Connected { .. } => return true,
                    TransportEvent::Disconnected { .. } => return false,
                    TransportEvent::Received { .. } => {}
                }
            }
            let mut server_events = Vec::new();
            server.poll(&mut TransportContext::new(
                &mut server_events,
                Duration::ZERO,
            ));
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("QUIC handshake did not resolve before deadline");
    }

    fn local_server(identity: &QuicServerIdentity) -> QuicTransport {
        QuicTransport::listen_with_identity_and_auth(
            "127.0.0.1:0".parse().unwrap(),
            identity,
            test_authenticator(),
        )
        .expect("listen")
    }

    #[test]
    fn accepted_client_data_is_published_once_with_connected() {
        let development =
            QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
        let mut server = local_server(&development.server_identity());
        let mut client = local_client(&development.client_trust());
        client
            .connect(server.local_addr().expect("server address"))
            .expect("connect issue");

        let deadline = Instant::now() + Duration::from_secs(5);
        let server_conn = 'handshake: loop {
            for event in poll_events(&mut server) {
                if let TransportEvent::Connected { conn, .. } = event {
                    break 'handshake conn;
                }
            }
            let _ = poll_events(&mut client);
            assert!(Instant::now() < deadline, "QUIC handshake timed out");
            std::thread::sleep(Duration::from_millis(10));
        };

        assert_eq!(
            server
                .take_client_data(server_conn)
                .and_then(|data| data.join_ticket),
            expected_client_data().join_ticket
        );
        assert!(server.take_client_data(server_conn).is_none());
    }

    fn open_factory_client(factory: &mut EndpointFactory, peer: SocketAddr) -> QuicTransport {
        match factory
            .open(EndpointMode::Client, peer)
            .expect("open client endpoint")
        {
            ActiveTransport::Quic(transport) => transport,
            ActiveTransport::Loopback(_) | ActiveTransport::FaultyLoopback(_) => {
                panic!("expected QUIC transport")
            }
        }
    }

    fn local_server_with_limits(
        identity: &QuicServerIdentity,
        limits: ServerAdmissionLimits,
    ) -> QuicTransport {
        QuicTransport::listen_with_config_and_limits(
            "127.0.0.1:0".parse().unwrap(),
            make_server_config(identity).expect("server config"),
            test_authenticator(),
            limits,
        )
        .expect("listen")
    }

    #[test]
    fn unconfigured_factory_has_no_implicit_quic_fallback() {
        let mut factory = EndpointFactory::new(None, None);
        let server_error = factory
            .open(EndpointMode::Server, "127.0.0.1:0".parse().unwrap())
            .err()
            .expect("unconfigured server must fail");
        assert!(server_error.to_string().contains("no transport configured"));
        let client_error = factory
            .open(EndpointMode::Client, "127.0.0.1:9".parse().unwrap())
            .err()
            .expect("unconfigured client must fail");
        assert!(client_error.to_string().contains("no transport configured"));
    }

    #[test]
    fn rejected_credentials_never_publish_connected_on_either_endpoint() {
        let development =
            QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
        let mut server = local_server(&development.server_identity());
        let address = server.local_addr().expect("server address");
        let mut client = QuicTransport::client_with_trust_and_credentials(
            &development.client_trust(),
            invalid_test_credentials(),
        )
        .expect("client");
        client.connect(address).expect("connect issue");

        let deadline = Instant::now() + Duration::from_secs(5);
        let mut client_rejected = false;
        let mut client_connected = false;
        let mut server_connected = false;
        while Instant::now() < deadline && !client_rejected {
            for event in poll_events(&mut client) {
                client_connected |= matches!(event, TransportEvent::Connected { .. });
                client_rejected |= matches!(
                    event,
                    TransportEvent::Disconnected {
                        reason: DisconnectReason::AuthRejected(_),
                        ..
                    }
                );
            }
            server_connected |= poll_events(&mut server)
                .iter()
                .any(|event| matches!(event, TransportEvent::Connected { .. }));
            std::thread::sleep(Duration::from_millis(10));
        }

        assert!(
            client_rejected,
            "client did not observe authentication rejection"
        );
        assert!(!client_connected, "rejected client published Connected");
        assert!(!server_connected, "server published rejected client");
        assert!(server.senders.is_empty());
    }

    #[test]
    fn oversized_first_stream_credential_is_rejected_before_connected() {
        let development =
            QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
        let mut server = local_server(&development.server_identity());
        let address = server.local_addr().expect("server address");
        let (runtime, _endpoint, connection) =
            raw_tls_connection(address, &development.client_trust());

        runtime.block_on(async {
            let (mut send, mut receive) = connection.open_bi().await.expect("auth stream");
            let mut header = [0u8; AUTH_REQUEST_HEADER_BYTES];
            header[..4].copy_from_slice(&AUTH_PROTOCOL_MAGIC.to_be_bytes());
            header[4] = AUTH_PROTOCOL_VERSION;
            header[5] = JOIN_TICKET_CREDENTIAL_KIND;
            header[6..].copy_from_slice(
                &((crate::core::join_ticket::MAX_JOIN_TICKET_BYTES + 1) as u16).to_be_bytes(),
            );
            send.write_all(&header).await.expect("oversized header");
            send.finish().expect("finish request");
            let mut ack = [0u8; AUTH_ACK_BYTES];
            if receive.read_exact(&mut ack).await.is_ok() {
                assert_eq!(ack[5], AUTH_ACK_REJECTED);
            }
        });

        std::thread::sleep(Duration::from_millis(20));
        assert!(!poll_events(&mut server)
            .iter()
            .any(|event| matches!(event, TransportEvent::Connected { .. })));
        assert!(server.senders.is_empty());
    }

    #[test]
    fn silent_tls_peer_times_out_without_connected_publication() {
        let development =
            QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
        let mut server = local_server(&development.server_identity());
        let address = server.local_addr().expect("server address");
        let (_runtime, _endpoint, connection) =
            raw_tls_connection(address, &development.client_trust());

        std::thread::sleep(AUTH_HANDSHAKE_TIMEOUT + Duration::from_millis(100));
        assert!(!poll_events(&mut server)
            .iter()
            .any(|event| matches!(event, TransportEvent::Connected { .. })));
        assert!(server.senders.is_empty());
        assert!(connection.close_reason().is_some());
    }

    #[test]
    fn local_development_pin_completes_real_handshake() {
        let development =
            QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
        let server = local_server(&development.server_identity());
        let client = local_client(&development.client_trust());
        assert!(run_handshake(server, client));
    }

    #[test]
    fn verifier_pool_bounds_stuck_callbacks_queue_and_transport_drop() {
        const WORKERS: usize = 2;
        const QUEUE_CAPACITY: usize = 2;

        let development =
            QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
        let verifier_pool =
            AuthVerifierPool::new(WORKERS, QUEUE_CAPACITY, "Acacia saturated verifier test")
                .expect("test verifier pool");
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let invocations = Arc::new(AtomicUsize::new(0));
        let authenticator: Arc<dyn AuthHandler> = Arc::new(SaturatingAuthenticator {
            invocations: invocations.clone(),
            entered: entered_tx,
            release: Mutex::new(release_rx),
        });
        let server_config =
            make_server_config(&development.server_identity()).expect("test server configuration");
        let server = QuicTransport::listen_with_config_limits_and_verifier(
            "127.0.0.1:0".parse().expect("loopback address"),
            server_config,
            authenticator.clone(),
            ServerAdmissionLimits::default(),
            verifier_pool.clone(),
        )
        .expect("saturated-verifier server");
        let address = server.local_addr().expect("server local address");
        let mut clients = Vec::with_capacity(WORKERS);
        for _ in 0..WORKERS {
            let mut client = local_client(&development.client_trust());
            client.connect(address).expect("connect issue");
            clients.push(client);
        }
        for _ in 0..WORKERS {
            entered_rx
                .recv_timeout(Duration::from_secs(5))
                .expect("verifier worker did not enter user callback");
        }
        assert_eq!(verifier_pool.started_workers(), WORKERS);
        assert_eq!(invocations.load(Ordering::Acquire), WORKERS);

        for _ in 0..QUEUE_CAPACITY {
            let cancelled = verifier_pool
                .submit(
                    authenticator.clone(),
                    address,
                    Zeroizing::new(TEST_TOKEN.to_vec()),
                )
                .expect("queue verifier request");
            drop(cancelled);
        }
        assert!(matches!(
            verifier_pool.submit(
                authenticator.clone(),
                address,
                Zeroizing::new(TEST_TOKEN.to_vec()),
            ),
            Err(AuthVerifierSubmitError::Saturated)
        ));

        let (drop_finished_tx, drop_finished_rx) = mpsc::channel();
        let drop_handle = std::thread::spawn(move || {
            drop(server);
            let _ = drop_finished_tx.send(());
        });
        let finished_within_deadline = drop_finished_rx
            .recv_timeout(Duration::from_millis(900))
            .is_ok();
        for _ in 0..WORKERS {
            let _ = release_tx.send(());
        }
        drop_handle.join().expect("server drop thread");

        let sentinel_authenticator: Arc<dyn AuthHandler> = Arc::new(ExactTokenAuthenticator);
        let sentinel_deadline = Instant::now() + Duration::from_secs(5);
        let sentinel = loop {
            match verifier_pool.submit(
                sentinel_authenticator.clone(),
                address,
                Zeroizing::new(TEST_TOKEN.to_vec()),
            ) {
                Ok(receiver) => break receiver,
                Err(AuthVerifierSubmitError::Saturated) if Instant::now() < sentinel_deadline => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(error) => panic!("sentinel verifier request failed: {error}"),
            }
        };
        assert!(matches!(
            sentinel.blocking_recv().expect("sentinel verifier result"),
            AuthResult::Accept(_)
        ));
        assert!(
            finished_within_deadline,
            "saturated verifier pool made QUIC transport drop unbounded"
        );
        assert_eq!(verifier_pool.started_workers(), WORKERS);
        assert_eq!(invocations.load(Ordering::Acquire), WORKERS);
        drop(clients);
    }

    #[test]
    fn endpoint_factory_binds_ipv4_clients_for_ipv4_peers_across_restarts() {
        let development =
            QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
        let server = local_server(&development.server_identity());
        let server_addr = server.local_addr().expect("server local address");
        let mut factory = EndpointFactory::new(
            Some(TransportChoice::Quic(
                QuicEndpointConfig::client_authenticated(
                    development.client_trust(),
                    test_credentials(),
                ),
            )),
            None,
        );

        let first = open_factory_client(&mut factory, server_addr);
        assert!(first.local_addr().expect("client local address").is_ipv4());
        drop(first);

        let restarted = open_factory_client(&mut factory, server_addr);
        assert!(restarted
            .local_addr()
            .expect("restarted client local address")
            .is_ipv4());
        assert!(run_handshake(server, restarted));
    }

    #[test]
    fn endpoint_factory_binds_ipv6_clients_for_ipv6_peers_when_available() {
        let Ok(probe) = std::net::UdpSocket::bind("[::1]:0") else {
            return;
        };
        drop(probe);

        let development =
            QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
        let server = QuicTransport::listen_with_identity_and_auth(
            "[::1]:0".parse().expect("IPv6 loopback address"),
            &development.server_identity(),
            test_authenticator(),
        )
        .expect("listen on IPv6 loopback");
        let server_addr = server.local_addr().expect("server local address");
        let mut factory = EndpointFactory::new(
            Some(TransportChoice::Quic(
                QuicEndpointConfig::client_authenticated(
                    development.client_trust(),
                    test_credentials(),
                ),
            )),
            None,
        );

        let client = open_factory_client(&mut factory, server_addr);
        assert!(client.local_addr().expect("client local address").is_ipv6());
        assert!(run_handshake(server, client));
    }

    #[test]
    fn disconnect_signal_closes_a_real_connection() {
        let development =
            QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
        let mut server = local_server(&development.server_identity());
        let addr = server.local_addr().expect("server local address");
        let mut client = local_client(&development.client_trust());
        let client_conn = client.connect(addr).expect("connect issue");

        let connect_deadline = Instant::now() + Duration::from_secs(5);
        let mut client_connected = false;
        let mut server_connected = false;
        while Instant::now() < connect_deadline && !(client_connected && server_connected) {
            client_connected |= poll_events(&mut client)
                .iter()
                .any(|event| matches!(event, TransportEvent::Connected { .. }));
            server_connected |= poll_events(&mut server)
                .iter()
                .any(|event| matches!(event, TransportEvent::Connected { .. }));
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(client_connected && server_connected);

        client.disconnect(client_conn);
        let disconnect_deadline = Instant::now() + Duration::from_secs(5);
        let mut client_closed_locally = false;
        let mut server_disconnected = false;
        while Instant::now() < disconnect_deadline
            && !(client_closed_locally && server_disconnected)
        {
            client_closed_locally |= poll_events(&mut client).iter().any(|event| {
                matches!(
                    event,
                    TransportEvent::Disconnected {
                        reason: DisconnectReason::LocalClose,
                        ..
                    }
                )
            });
            server_disconnected |= poll_events(&mut server)
                .iter()
                .any(|event| matches!(event, TransportEvent::Disconnected { .. }));
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(client_closed_locally, "client did not report local close");
        assert!(server_disconnected, "server did not observe remote close");
    }

    #[test]
    fn disconnect_then_immediate_transport_drop_reaches_the_remote_peer() {
        let development =
            QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
        let mut server = local_server(&development.server_identity());
        let addr = server.local_addr().expect("server local address");
        let mut client = local_client(&development.client_trust());
        let client_conn = client.connect(addr).expect("connect issue");

        let connect_deadline = Instant::now() + Duration::from_secs(5);
        let mut client_connected = false;
        let mut server_connected = false;
        while Instant::now() < connect_deadline && !(client_connected && server_connected) {
            client_connected |= poll_events(&mut client)
                .iter()
                .any(|event| matches!(event, TransportEvent::Connected { .. }));
            server_connected |= poll_events(&mut server)
                .iter()
                .any(|event| matches!(event, TransportEvent::Connected { .. }));
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(client_connected && server_connected);

        // Runtime/session stop performs this exact sequence. Disconnect must
        // remain nonblocking, while transport teardown supplies the bounded
        // grace window in which the driver and endpoint flush the close frame.
        client.disconnect(client_conn);
        drop(client);

        let disconnect_deadline = Instant::now() + Duration::from_secs(5);
        let mut server_observed_remote_close = false;
        while Instant::now() < disconnect_deadline && !server_observed_remote_close {
            server_observed_remote_close |= poll_events(&mut server).iter().any(|event| {
                matches!(
                    event,
                    TransportEvent::Disconnected {
                        reason: DisconnectReason::RemoteClose,
                        ..
                    }
                )
            });
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            server_observed_remote_close,
            "server did not observe the immediate-drop client's close frame"
        );
    }

    #[test]
    fn identity_clones_share_a_redacted_zeroizing_key_allocation() {
        let development =
            QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
        let identity = development.server_identity();
        let clone = identity.clone();

        assert!(Arc::ptr_eq(
            &identity.private_key_der,
            &clone.private_key_der
        ));
        assert_eq!(
            format!("{:?}", identity.private_key_der),
            "<redacted private key>"
        );
        assert!(!format!("{identity:?}").contains("PrivatePkcs8KeyDer"));
    }

    #[test]
    fn incompatible_alpn_is_rejected_during_real_handshake() {
        let development =
            QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
        let server = local_server(&development.server_identity());
        let trust = development.client_trust();
        let mut rustls_cfg =
            make_rustls_client_config_with_trust(&trust).expect("rustls client config");
        rustls_cfg.alpn_protocols = vec![b"acacia-game/2".to_vec()];
        let client_cfg = wrap_client_config(rustls_cfg).expect("quinn client config");
        let client = QuicTransport::client_with_config_and_server_name_and_credentials(
            client_cfg,
            Some("localhost".to_string()),
            Some(test_credentials()),
        )
        .expect("mismatched client");

        assert!(!run_handshake(server, client));
    }

    #[test]
    fn pending_handshake_saturation_refuses_without_spawning_a_connection() {
        let development =
            QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
        let server = local_server_with_limits(
            &development.server_identity(),
            ServerAdmissionLimits {
                pending_handshakes: 0,
                active_connections: 1,
                sender_queue: 1,
            },
        );
        let client = local_client(&development.client_trust());

        assert!(!run_handshake(server, client));
    }

    #[test]
    fn active_connection_saturation_closes_excess_connection() {
        let development =
            QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
        let mut server = local_server_with_limits(
            &development.server_identity(),
            ServerAdmissionLimits {
                pending_handshakes: 2,
                active_connections: 1,
                sender_queue: 1,
            },
        );
        let addr = server.local_addr().expect("server local address");
        let mut first = local_client(&development.client_trust());
        first.connect(addr).expect("first connect issue");

        let first_deadline = Instant::now() + Duration::from_secs(5);
        let mut first_client_connected = false;
        let mut server_connected_count = 0;
        while Instant::now() < first_deadline
            && !(first_client_connected && server_connected_count == 1)
        {
            first_client_connected |= poll_events(&mut first)
                .iter()
                .any(|event| matches!(event, TransportEvent::Connected { .. }));
            server_connected_count += poll_events(&mut server)
                .iter()
                .filter(|event| matches!(event, TransportEvent::Connected { .. }))
                .count();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(first_client_connected, "first client did not connect");
        assert_eq!(
            server_connected_count, 1,
            "server did not accept first client"
        );
        assert_eq!(server.senders.len(), 1);

        let mut second = local_client(&development.client_trust());
        second.connect(addr).expect("second connect issue");
        let second_deadline = Instant::now() + Duration::from_secs(5);
        let mut second_disconnected = false;
        while Instant::now() < second_deadline && !second_disconnected {
            second_disconnected |= poll_events(&mut second)
                .iter()
                .any(|event| matches!(event, TransportEvent::Disconnected { .. }));
            server_connected_count += poll_events(&mut server)
                .iter()
                .filter(|event| matches!(event, TransportEvent::Connected { .. }))
                .count();
            let _ = poll_events(&mut first);
            std::thread::sleep(Duration::from_millis(10));
        }

        assert!(
            second_disconnected,
            "excess client was not closed at active capacity"
        );
        assert_eq!(server_connected_count, 1);
        assert_eq!(server.senders.len(), 1);
    }

    #[test]
    fn sender_publication_saturation_closes_without_waiting_for_engine_poll() {
        let development =
            QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
        let mut server = local_server_with_limits(
            &development.server_identity(),
            ServerAdmissionLimits {
                pending_handshakes: 2,
                active_connections: 2,
                sender_queue: 1,
            },
        );
        let addr = server.local_addr().expect("server local address");
        let mut first = local_client(&development.client_trust());
        let mut second = local_client(&development.client_trust());
        first.connect(addr).expect("first connect issue");
        second.connect(addr).expect("second connect issue");

        // Deliberately do not poll the server: one accepted sender fills the
        // publication queue and the other connection must close immediately
        // instead of blocking an accept task on that queue.
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut disconnected_clients = 0;
        let mut first_disconnected = false;
        let mut second_disconnected = false;
        while Instant::now() < deadline && disconnected_clients == 0 {
            if !first_disconnected
                && poll_events(&mut first)
                    .iter()
                    .any(|event| matches!(event, TransportEvent::Disconnected { .. }))
            {
                first_disconnected = true;
                disconnected_clients += 1;
            }
            if !second_disconnected
                && poll_events(&mut second)
                    .iter()
                    .any(|event| matches!(event, TransportEvent::Disconnected { .. }))
            {
                second_disconnected = true;
                disconnected_clients += 1;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            disconnected_clients, 1,
            "exactly one excess connection should be closed"
        );

        let server_deadline = Instant::now() + Duration::from_secs(5);
        let mut server_connected_count = 0;
        while Instant::now() < server_deadline && server_connected_count == 0 {
            server_connected_count += poll_events(&mut server)
                .iter()
                .filter(|event| matches!(event, TransportEvent::Connected { .. }))
                .count();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(server_connected_count, 1);
        assert_eq!(server.senders.len(), 1);
    }

    #[test]
    fn exact_pin_rejects_another_valid_development_identity() {
        let expected =
            QuicLocalDevelopmentIdentity::generate("localhost").expect("expected identity");
        let presented =
            QuicLocalDevelopmentIdentity::generate("localhost").expect("presented identity");
        let server = local_server(&presented.server_identity());
        let client = local_client(&expected.client_trust());
        assert!(!run_handshake(server, client));
    }

    #[test]
    fn exact_pin_still_enforces_server_name() {
        let development =
            QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
        let wrong_name = QuicClientTrust::pinned_certificate(
            "not-localhost.invalid",
            development.certificate_der().to_vec(),
        )
        .expect("pin config");
        let server = local_server(&development.server_identity());
        let client = local_client(&wrong_name);
        assert!(!run_handshake(server, client));
    }

    #[test]
    fn custom_root_completes_real_handshake() {
        let development =
            QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
        let trust = QuicClientTrust::custom_roots(
            "localhost",
            vec![development.certificate_der().to_vec()],
        )
        .expect("custom root");
        let server = local_server(&development.server_identity());
        let client = local_client(&trust);
        assert!(run_handshake(server, client));
    }

    #[test]
    fn default_webpki_client_rejects_self_signed_server() {
        let development =
            QuicLocalDevelopmentIdentity::generate("localhost").expect("development identity");
        let server = local_server(&development.server_identity());
        let client =
            QuicTransport::client_with_credentials(test_credentials()).expect("default client");
        assert!(!run_handshake(server, client));
    }

    #[test]
    fn malformed_tls_configuration_is_rejected_before_start() {
        assert_eq!(
            QuicClientTrust::webpki("").unwrap_err(),
            QuicConfigError::EmptyServerName
        );
        assert_eq!(
            QuicServerIdentity::from_der(Vec::new(), vec![1]).unwrap_err(),
            QuicConfigError::EmptyCertificateChain
        );
        assert!(matches!(
            QuicClientTrust::pinned_certificate("localhost", vec![1, 2, 3]),
            Err(QuicConfigError::InvalidCertificate { index: 0, .. })
        ));
    }
}

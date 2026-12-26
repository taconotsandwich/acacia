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
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use bytes::Bytes;
use flume::{Receiver, Sender as FlumeSender, TrySendError};
use quinn::crypto::rustls::{QuicClientConfig, QuicServerConfig};
use quinn::{ClientConfig, Endpoint, ServerConfig};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
use tokio::runtime::Runtime;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};
use tokio::task::JoinSet;
use zeroize::Zeroizing;

use crate::core::auth::{AuthHandler, AuthResult, ClientData, JOIN_TICKET_CREDENTIAL_KIND, NetworkCredentials};
use crate::core::channel::ChannelKind;
use crate::core::error::DisconnectReason;
use crate::core::transport::{Transport, TransportContext, TransportError, TransportEvent};

mod auth;
mod budget;
mod config;
mod connection;
mod driver;
mod inbound;
mod tls;
mod transport;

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
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.0.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.0.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

#[cfg(test)]
use super::auth::AuthVerifierSubmitError;
use super::auth::{AuthVerifierPool, process_auth_verifier_pool};
use super::budget::{ByteBudget, ByteReservation, shutdown_runtime_until};
use super::next_connection_id as next_conn_id;
use auth::{authenticate_quic_client, authenticate_quic_server, resolve_auth_rejection_reason};
use budget::{ConnectionSender, DriverCompletionGuard, SendCmd};
use config::{
    ADMISSION_OVERFLOW_WARN_INTERVAL, AUTH_ACK_ACCEPTED, AUTH_ACK_BYTES, AUTH_ACK_REJECTED, AUTH_PROTOCOL_MAGIC,
    AUTH_PROTOCOL_VERSION, AUTH_REQUEST_HEADER_BYTES, CONNECTION_DRIVER_SHUTDOWN_TIMEOUT, FRAME_BODY_DEADLINE_BASE,
    FRAME_BODY_MIN_BYTES_PER_SECOND, FRAME_DEADLINE_CLOSE_CODE, FRAME_DEADLINE_REASON, INBOUND_GUARANTEED_BYTE_BUDGET,
    INBOUND_GUARANTEED_BYTES_PER_CONNECTION, INBOUND_OVERFLOW_WARN_INTERVAL, INBOUND_SHARED_BYTE_BUDGET,
    QuicTrustRoots, SERVER_BUSY_CLOSE_CODE, SERVER_BUSY_REASON, STREAM_RECEIVE_WINDOW,
};
use driver::drive_connection;
#[cfg(test)]
use driver::{ConnectionBodyProgress, FrameBodyError, frame_body_deadline, read_frame_body};
use inbound::{
    ConnectionInboundBudget, InboundBudget, InboundBudgetLimits, LastWarn, QueuedInboundEvent, take_warning_slot,
    try_send_received, wait_for_shutdown,
};
#[cfg(any(test, feature = "insecure-skip-verify"))]
use tls::make_client_config_insecure;
use tls::{make_client_config, make_client_config_with_trust, make_server_config};
#[cfg(test)]
use tls::{make_rustls_client_config_with_trust, wrap_client_config};
use transport::ServerAdmissionLimits;

pub use config::{
    ACCEPTED_SENDER_QUEUE_CAPACITY, AUTH_HANDSHAKE_TIMEOUT, INBOUND_BYTE_BUDGET_PER_CONNECTION,
    INBOUND_QUEUE_BYTE_BUDGET, INBOUND_QUEUE_CAPACITY, MAX_ACCEPTED_CONNECTIONS, MAX_CERTIFICATE_CHAIN_LENGTH,
    MAX_CERTIFICATE_DER_BYTES, MAX_FRAME_BYTES, MAX_PENDING_HANDSHAKES, MAX_PRIVATE_KEY_DER_BYTES,
    MAX_SERVER_NAME_BYTES, NetworkServerIdentity, OUTBOUND_BYTE_BUDGET_PER_CONNECTION, QUIC_ALPN, QuicClientTrust,
    QuicConfigError, QuicConnId, QuicEndpointConfig, QuicLocalDevelopmentIdentity,
};
pub use transport::QuicTransport;

pub(crate) use driver::truncate_reason;

pub(crate) const MAX_REJECT_REASON_BYTES: usize = 256;

#[cfg(test)]
#[path = "../../tests/core/transport/quic/byte_budget_tests/mod.rs"]
mod byte_budget_tests;
#[cfg(test)]
#[path = "../../tests/core/transport/quic/cert_verifier_tests/mod.rs"]
mod cert_verifier_tests;
#[cfg(test)]
#[path = "../../tests/core/transport/quic/reason_truncate_tests/mod.rs"]
mod reason_truncate_tests;

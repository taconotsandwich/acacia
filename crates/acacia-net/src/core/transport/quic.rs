//! QUIC transport implemented over `quinn` 0.11.
//!
//! Threading model: a tokio runtime owns the `quinn::Endpoint` and spawns
//! per-connection reader / writer tasks. The synchronous `Transport::poll`
//! method drains an inbound flume channel that those tasks feed.
//!
//! Channel mapping:
//! - `ReliableOrdered`   -> a single bidirectional QUIC stream opened lazily
//!                          on first send. Bytes are length-prefixed within
//!                          the stream so multiple messages can ride one
//!                          stream without confusing the reader.
//! - `ReliableUnordered` -> a fresh unidirectional QUIC stream per send.
//! - `Unreliable`        -> QUIC datagram.
//!
//! Cert handling (W9 S-C1):
//! - The server side generates a self-signed cert at endpoint construction
//!   (real deployments will configure a real cert; the trait is shaped to
//!   accept that in W10).
//! - The default client side trusts Mozilla's WebPKI root store
//!   (`webpki-roots`). It will *not* accept a self-signed peer cert.
//! - Tests and harnesses that need to dial a self-signed server opt in to
//!   the `insecure-skip-verify` feature flag *and* call
//!   [`QuicTransport::client_with_insecure_verifier`] explicitly. Building
//!   the default [`QuicTransport::client`] never installs the `NoVerify`
//!   verifier, so production cdylibs cannot accidentally ship it.
//!
//! See `prototypes/friction-a.md` lines 156-165 for the original wire
//! plumbing rationale; this implementation reuses the strategy but presents
//! it through the `Transport` trait.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use bytes::{BufMut, Bytes, BytesMut};
use flume::{Receiver, Sender as FlumeSender, TrySendError};
use quinn::crypto::rustls::QuicClientConfig;
use quinn::{ClientConfig, Endpoint, ServerConfig};
use rustls::pki_types::PrivateKeyDer;
#[cfg(any(test, feature = "insecure-skip-verify"))]
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use tokio::runtime::Runtime;

use crate::core::auth::{AcceptAll, AuthHandler, AuthResult};
use crate::core::channel::ChannelKind;
use crate::core::error::DisconnectReason;
use crate::core::transport::{Transport, TransportContext, TransportError, TransportEvent};

/// Per-frame size cap (encoder and reader both enforce). 16 MiB matches the
/// common ceiling for QUIC stream-message frameworks and bounds the receiver
/// allocation against a malicious 4-byte length prefix (B7 in W4.5 review).
pub const MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;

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

/// W10 M3: minimum interval between "inbound channel full" warnings per
/// connection. Without rate limiting an overloaded engine could burn the
/// log with one warning per dropped frame.
const INBOUND_OVERFLOW_WARN_INTERVAL: std::time::Duration = std::time::Duration::from_secs(1);

/// Connection identifier in the QUIC world.
pub type QuicConnId = u64;

static NEXT_CONN_ID: AtomicU64 = AtomicU64::new(1);

fn next_conn_id() -> QuicConnId {
    NEXT_CONN_ID.fetch_add(1, Ordering::Relaxed)
}

// ---------------------------------------------------------------------------
// Cert / verifier plumbing
// ---------------------------------------------------------------------------

/// A `ServerCertVerifier` that accepts any cert.
///
/// **DANGEROUS. Tests and harnesses only.** This type is gated behind the
/// `insecure-skip-verify` Cargo feature so the production cdylib never
/// links it. Default `QuicTransport::client()` builds the standard rustls
/// verifier rooted at the Mozilla WebPKI store; clients that want to dial
/// a self-signed peer must explicitly enable the feature *and* construct
/// the transport via [`QuicTransport::client_with_insecure_verifier`].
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

fn make_server_config() -> Result<ServerConfig, TransportError> {
    let certified = rcgen::generate_simple_self_signed(vec!["localhost".into()])
        .map_err(|e| TransportError::Other(format!("rcgen: {e}")))?;
    let cert_der = certified.cert.der().clone();
    let key_der: PrivateKeyDer<'static> =
        PrivateKeyDer::try_from(certified.signing_key.serialize_der())
            .map_err(|e| TransportError::Other(format!("private key: {e:?}")))?;
    let mut server_cfg = ServerConfig::with_single_cert(vec![cert_der], key_der)
        .map_err(|e| TransportError::Other(format!("server cfg: {e}")))?;
    let mut transport = quinn::TransportConfig::default();
    // Do NOT set max_concurrent_uni_streams(0) (friction-b regression).
    transport.max_concurrent_uni_streams(64u32.into());
    transport.max_concurrent_bidi_streams(64u32.into());
    server_cfg.transport_config(Arc::new(transport));
    Ok(server_cfg)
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

    let quic_cfg = QuicClientConfig::try_from(rustls_cfg)
        .map_err(|e| TransportError::Other(format!("quic client cfg: {e}")))?;
    let mut client_cfg = ClientConfig::new(Arc::new(quic_cfg));
    let mut transport = quinn::TransportConfig::default();
    transport.max_concurrent_uni_streams(64u32.into());
    transport.max_concurrent_bidi_streams(64u32.into());
    client_cfg.transport_config(Arc::new(transport));
    Ok(client_cfg)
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

    let quic_cfg = QuicClientConfig::try_from(rustls_cfg)
        .map_err(|e| TransportError::Other(format!("quic client cfg: {e}")))?;
    let mut client_cfg = ClientConfig::new(Arc::new(quic_cfg));
    let mut transport = quinn::TransportConfig::default();
    transport.max_concurrent_uni_streams(64u32.into());
    transport.max_concurrent_bidi_streams(64u32.into());
    client_cfg.transport_config(Arc::new(transport));
    Ok(client_cfg)
}

// ---------------------------------------------------------------------------
// Per-connection send commands
// ---------------------------------------------------------------------------

enum SendCmd {
    Send {
        channel: ChannelKind,
        payload: Bytes,
    },
    Disconnect,
}

/// W10 M3: shared "last warned" timestamp per connection. Drivers and
/// stream readers clone the `Arc` so all overflow logs against a single
/// connection share a single rate-limit window.
type LastWarn = Arc<Mutex<Option<Instant>>>;

/// W10 M3: try to send a `TransportEvent::Received` into the bounded
/// inbound channel. On `Full`, drop the frame and emit a rate-limited
/// `tracing::warn`. Returns `true` if the receiver is still connected;
/// `false` means the channel is permanently closed (caller exits its
/// loop).
fn try_send_received(
    tx: &FlumeSender<TransportEvent<QuicConnId>>,
    conn_id: QuicConnId,
    last_warn: &LastWarn,
    ev: TransportEvent<QuicConnId>,
) -> bool {
    match tx.try_send(ev) {
        Ok(()) => true,
        Err(TrySendError::Disconnected(_)) => false,
        Err(TrySendError::Full(_)) => {
            let mut guard = last_warn.lock().unwrap_or_else(|e| e.into_inner());
            let now = Instant::now();
            let should_warn = match *guard {
                None => true,
                Some(t) => now.duration_since(t) >= INBOUND_OVERFLOW_WARN_INTERVAL,
            };
            if should_warn {
                *guard = Some(now);
                drop(guard);
                tracing::warn!(
                    target: "acacia_net::transport",
                    "inbound channel full, dropping frame"
                );
                let _ = conn_id; // conn_id present for future structured field
            }
            // Dropped on purpose. Stream stays open.
            true
        }
    }
}

// ---------------------------------------------------------------------------
// Public transport handle
// ---------------------------------------------------------------------------

/// QUIC transport implementing the `Transport` trait.
///
/// Owns a tokio `Runtime` and a `quinn::Endpoint`. Spawns background tasks
/// for accepting / driving connections; the synchronous `poll` method
/// drains an inbound flume channel.
pub struct QuicTransport {
    runtime: Arc<Runtime>,
    endpoint: Endpoint,
    inbound_rx: Receiver<TransportEvent<QuicConnId>>,
    inbound_tx: FlumeSender<TransportEvent<QuicConnId>>,
    /// Per-connection send command channels.
    senders: HashMap<QuicConnId, FlumeSender<SendCmd>>,
    /// Acceptor task pushes (conn_id, send_cmd_tx) here on every accepted
    /// connection; `poll` drains them into `senders`.
    new_sender_rx: Option<Receiver<(QuicConnId, FlumeSender<SendCmd>)>>,
    /// Server-side auth handler. Consulted by the acceptor task on every
    /// incoming connection. `Reject` closes the connection before any
    /// `Connected` event is emitted.
    auth_handler: Arc<dyn AuthHandler>,
}

impl QuicTransport {
    /// Create a transport in *listen* mode bound to `addr`. The endpoint
    /// accepts incoming connections; clients constructed via
    /// [`Self::client`] can connect to it.
    pub fn listen(addr: SocketAddr) -> Result<Self, TransportError> {
        Self::listen_with_auth(addr, Arc::new(AcceptAll))
    }

    /// Same as [`Self::listen`] but installs a server-side
    /// [`AuthHandler`]. The acceptor task consults the handler for every
    /// incoming connection; `AuthResult::Reject` closes the connection
    /// before any `Connected` event is surfaced.
    pub fn listen_with_auth(
        addr: SocketAddr,
        auth: Arc<dyn AuthHandler>,
    ) -> Result<Self, TransportError> {
        let _ = rustls::crypto::ring::default_provider().install_default();

        let runtime = Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(1)
                .enable_all()
                .build()
                .map_err(|e| TransportError::Other(format!("tokio: {e}")))?,
        );
        let server_cfg = make_server_config()?;
        let endpoint = {
            let _guard = runtime.enter();
            Endpoint::server(server_cfg, addr)
                .map_err(|e| TransportError::Other(format!("endpoint: {e}")))?
        };
        let (inbound_tx, inbound_rx) = flume::bounded(INBOUND_QUEUE_CAPACITY);
        let mut this = Self {
            runtime,
            endpoint,
            inbound_rx,
            inbound_tx,
            senders: HashMap::new(),
            new_sender_rx: None,
            auth_handler: auth,
        };
        this.spawn_acceptor();
        Ok(this)
    }

    /// Create a transport in *client* mode using the production verifier
    /// (Mozilla WebPKI roots). The endpoint binds to an ephemeral local
    /// port. Use [`Self::connect`] to initiate outbound connections.
    ///
    /// To dial a peer that presents a self-signed cert (tests, dev tools),
    /// build with `--features insecure-skip-verify` and use
    /// [`Self::client_with_insecure_verifier`] instead.
    pub fn client() -> Result<Self, TransportError> {
        Self::client_with_config(make_client_config()?)
    }

    /// Create a transport in *client* mode using the **insecure** verifier
    /// that trusts any server cert. Gated behind the `insecure-skip-verify`
    /// feature so production cdylibs cannot accidentally link this path.
    ///
    /// Tests, smoke examples, and local dev tools that dial a self-signed
    /// peer use this; anyone else must not.
    #[cfg(any(test, feature = "insecure-skip-verify"))]
    pub fn client_with_insecure_verifier() -> Result<Self, TransportError> {
        Self::client_with_config(make_client_config_insecure()?)
    }

    fn client_with_config(client_cfg: ClientConfig) -> Result<Self, TransportError> {
        let _ = rustls::crypto::ring::default_provider().install_default();

        let runtime = Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(1)
                .enable_all()
                .build()
                .map_err(|e| TransportError::Other(format!("tokio: {e}")))?,
        );
        let mut endpoint = {
            let _guard = runtime.enter();
            Endpoint::client("0.0.0.0:0".parse().unwrap())
                .map_err(|e| TransportError::Other(format!("endpoint: {e}")))?
        };
        endpoint.set_default_client_config(client_cfg);
        let (inbound_tx, inbound_rx) = flume::bounded(INBOUND_QUEUE_CAPACITY);
        Ok(Self {
            runtime,
            endpoint,
            inbound_rx,
            inbound_tx,
            senders: HashMap::new(),
            new_sender_rx: None,
            // Client never accepts inbound connections, so the auth handler
            // is unused. `AcceptAll` is a harmless default.
            auth_handler: Arc::new(AcceptAll),
        })
    }

    /// Locally-bound socket address.
    pub fn local_addr(&self) -> Result<SocketAddr, TransportError> {
        self.endpoint
            .local_addr()
            .map_err(|e| TransportError::Other(format!("local_addr: {e}")))
    }

    /// Initiate an outbound connection. Returns the local `QuicConnId`.
    fn do_connect(&mut self, peer: SocketAddr) -> Result<QuicConnId, TransportError> {
        let conn_id = next_conn_id();
        let endpoint = self.endpoint.clone();
        let inbound_tx = self.inbound_tx.clone();
        let (cmd_tx, cmd_rx) = flume::bounded::<SendCmd>(1024);
        self.senders.insert(conn_id, cmd_tx);

        self.runtime.spawn(async move {
            match endpoint.connect(peer, "localhost") {
                Ok(connecting) => match connecting.await {
                    Ok(conn) => {
                        // W10 M3: bounded channel; use send_async so a
                        // backlogged engine doesn't block the tokio worker
                        // thread on a lifecycle event we cannot afford to
                        // drop.
                        let _ = inbound_tx
                            .send_async(TransportEvent::Connected {
                                conn: conn_id,
                                addr: peer,
                            })
                            .await;
                        drive_connection(conn_id, conn, cmd_rx, inbound_tx).await;
                    }
                    Err(e) => {
                        let _ = inbound_tx
                            .send_async(TransportEvent::Disconnected {
                                conn: conn_id,
                                reason: DisconnectReason::Lost(format!("connect failed: {e}")),
                            })
                            .await;
                    }
                },
                Err(e) => {
                    let _ = inbound_tx
                        .send_async(TransportEvent::Disconnected {
                            conn: conn_id,
                            reason: DisconnectReason::Lost(format!("connect error: {e}")),
                        })
                        .await;
                }
            }
        });

        Ok(conn_id)
    }

    fn spawn_acceptor(&mut self) {
        let endpoint = self.endpoint.clone();
        let inbound_tx = self.inbound_tx.clone();
        let auth = self.auth_handler.clone();
        let (new_sender_tx, new_sender_rx) =
            flume::unbounded::<(QuicConnId, FlumeSender<SendCmd>)>();
        self.new_sender_rx = Some(new_sender_rx);

        self.runtime.spawn(async move {
            loop {
                let incoming = match endpoint.accept().await {
                    Some(i) => i,
                    None => break,
                };
                let inbound_tx = inbound_tx.clone();
                let new_sender_tx = new_sender_tx.clone();
                let auth = auth.clone();
                tokio::spawn(async move {
                    match incoming.await {
                        Ok(conn) => {
                            let addr = conn.remote_address();
                            // W4: consult the registered `AuthHandler`
                            // before surfacing `TransportEvent::Connected`.
                            // The wire token format is consumer-defined; an
                            // empty token means "no application token".
                            // `Reject` closes the connection so no Connected
                            // event is ever emitted.
                            match auth.authorize(addr, &[]) {
                                AuthResult::Reject(reason) => {
                                    // W9 S-H5: cap the reason that leaves
                                    // the server too -- server-side code
                                    // is normally well-behaved, but we
                                    // defend in depth so a buggy
                                    // `AuthHandler` cannot pack >256
                                    // bytes into the QUIC close frame
                                    // either.
                                    let truncated = truncate_reason(reason.0.as_bytes());
                                    tracing::info!(
                                        target: "acacia_net",
                                        "auth rejected {}: {}",
                                        addr,
                                        truncated
                                    );
                                    conn.close(1u32.into(), truncated.as_bytes());
                                    return;
                                }
                                AuthResult::Accept(_client_data) => {
                                    // Accept: fall through. ClientData is
                                    // currently dropped here; surfacing it
                                    // through `NetEvent::Connected` is
                                    // tracked in `core/auth.rs`.
                                }
                            }
                            let conn_id = next_conn_id();
                            let (cmd_tx, cmd_rx) = flume::bounded::<SendCmd>(1024);
                            let _ = new_sender_tx.send((conn_id, cmd_tx));
                            // W10 M3: lifecycle events go through send_async
                            // so the bounded inbound channel cannot wedge
                            // the tokio worker thread on a Connected event.
                            let _ = inbound_tx
                                .send_async(TransportEvent::Connected {
                                    conn: conn_id,
                                    addr,
                                })
                                .await;
                            drive_connection(conn_id, conn, cmd_rx, inbound_tx).await;
                        }
                        Err(e) => {
                            tracing::warn!("incoming handshake failed: {e}");
                        }
                    }
                });
            }
        });
    }
}

impl Transport for QuicTransport {
    type ConnectionId = QuicConnId;

    fn poll(&mut self, ctx: &mut TransportContext<Self::ConnectionId>) {
        // Drain any newly-accepted server-side connections' sender handles.
        if let Some(rx) = &self.new_sender_rx {
            while let Ok((conn, sender)) = rx.try_recv() {
                self.senders.insert(conn, sender);
            }
        }
        // Drain inbound events.
        while let Ok(ev) = self.inbound_rx.try_recv() {
            if let TransportEvent::Disconnected { conn, .. } = &ev {
                self.senders.remove(conn);
            }
            ctx.push(ev);
        }
    }

    fn send(
        &mut self,
        conn: Self::ConnectionId,
        channel: ChannelKind,
        payload: Bytes,
    ) -> Result<(), TransportError> {
        let tx = self.senders.get(&conn).ok_or_else(|| {
            TransportError::UnknownConnection(format!("quic conn {conn} not found"))
        })?;
        tx.try_send(SendCmd::Send { channel, payload })
            .map_err(|e| match e {
                flume::TrySendError::Full(_) => TransportError::Backpressure,
                flume::TrySendError::Disconnected(_) => TransportError::Closed,
            })
    }

    fn disconnect(&mut self, conn: Self::ConnectionId) {
        if let Some(tx) = self.senders.remove(&conn) {
            let _ = tx.send(SendCmd::Disconnect);
        }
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
    inbound_tx: FlumeSender<TransportEvent<QuicConnId>>,
) {
    // W10 M3: shared per-connection last-warned timestamp. All stream
    // readers and the datagram path clone this `Arc` so overflow warnings
    // against this connection share one rate-limit window.
    let last_warn: LastWarn = Arc::new(Mutex::new(None));

    let reader_conn = conn.clone();
    let reader_tx = inbound_tx.clone();
    let reader_last_warn = last_warn.clone();
    let reader_handle = tokio::spawn(async move {
        loop {
            tokio::select! {
                accept = reader_conn.accept_bi() => {
                    match accept {
                        Ok((_send, recv)) => {
                            let tx = reader_tx.clone();
                            let lw = reader_last_warn.clone();
                            tokio::spawn(read_stream(conn_id, recv, ChannelKind::ReliableOrdered, tx, lw));
                        }
                        Err(_) => break,
                    }
                }
                accept_uni = reader_conn.accept_uni() => {
                    match accept_uni {
                        Ok(recv) => {
                            let tx = reader_tx.clone();
                            let lw = reader_last_warn.clone();
                            tokio::spawn(read_stream(conn_id, recv, ChannelKind::ReliableUnordered, tx, lw));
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
    });

    // Writer task: per-channel lazy stream open. Bi-directional reliable
    // stream is opened on first ReliableOrdered send; uni-streams are
    // per-send.
    let writer_conn = conn.clone();
    let writer_handle = tokio::spawn(async move {
        let mut bi_send: Option<quinn::SendStream> = None;
        loop {
            let cmd = match cmd_rx.recv_async().await {
                Ok(c) => c,
                Err(_) => break,
            };
            match cmd {
                SendCmd::Send { channel, payload } => match channel {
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
                },
                SendCmd::Disconnect => {
                    writer_conn.close(0u32.into(), b"local close");
                    break;
                }
            }
        }
    });

    // Wait for the connection to fully close, then emit the disconnect.
    let close_err = conn.closed().await;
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
        .send_async(TransportEvent::Disconnected {
            conn: conn_id,
            reason,
        })
        .await;
    // Reader and writer will fall out of their loops once the connection is
    // closed; we don't need to abort them explicitly.
    let _ = reader_handle;
    let _ = writer_handle;
}

async fn read_stream(
    conn_id: QuicConnId,
    mut recv: quinn::RecvStream,
    channel: ChannelKind,
    out: FlumeSender<TransportEvent<QuicConnId>>,
    last_warn: LastWarn,
) {
    // Frames inside a stream are length-prefixed: u32 BE length then payload.
    // We enforce `MAX_FRAME_BYTES` as a per-frame ceiling: an attacker (or
    // any peer after handshake) framing a header that declares more than the
    // cap causes us to drop the stream rather than extend `BytesMut` until
    // OOM (B7 in W4.5 review).
    let mut buf = BytesMut::new();
    loop {
        let mut chunk = vec![0u8; 4096];
        match recv.read(&mut chunk).await {
            Ok(Some(n)) => {
                buf.extend_from_slice(&chunk[..n]);
                while buf.len() >= 4 {
                    let len = u32::from_be_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
                    if len > MAX_FRAME_BYTES {
                        tracing::warn!(
                            target: "acacia_net",
                            "quic stream frame {} bytes exceeds MAX_FRAME_BYTES ({}); closing stream",
                            len,
                            MAX_FRAME_BYTES
                        );
                        // Close the stream with a protocol-violation code so
                        // the peer surface sees an error rather than a hang.
                        let _ = recv.stop(2u32.into());
                        return;
                    }
                    if buf.len() < 4 + len {
                        break;
                    }
                    let _ = buf.split_to(4);
                    let payload = buf.split_to(len).freeze();
                    // W10 M3: bounded inbound channel -- drop the frame
                    // (with a rate-limited warn) on overflow. The QUIC
                    // stream itself stays open: the peer is not punished
                    // for our local engine backlog. Only a permanently
                    // disconnected receiver causes us to exit.
                    if !try_send_received(
                        &out,
                        conn_id,
                        &last_warn,
                        TransportEvent::Received {
                            conn: conn_id,
                            channel,
                            bytes: payload,
                        },
                    ) {
                        return;
                    }
                }
            }
            Ok(None) => break,
            Err(e) => {
                tracing::trace!("read err: {e}");
                break;
            }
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
    let len = payload.len() as u32;
    let mut buf = BytesMut::with_capacity(4 + payload.len());
    buf.put_u32(len);
    buf.extend_from_slice(payload);
    send.write_all(&buf).await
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
mod cert_verifier_tests {
    use super::*;

    /// The default `QuicTransport::client()` constructor must not install
    /// `NoVerify` -- it must build a real verifier (`webpki-roots`-backed
    /// rustls). We exercise the public constructor and assert that
    /// dialing a peer that ships a freshly-generated self-signed cert
    /// *fails* (the production verifier rejects unknown roots).
    ///
    /// Before the W9 fix, `QuicTransport::client()` installed the
    /// `NoVerify` verifier unconditionally and this dial succeeded.
    /// After the fix, the dial fails with a TLS error.
    #[test]
    fn default_client_rejects_self_signed_server() {
        use std::time::{Duration, Instant};

        // Build a server that presents a fresh self-signed cert.
        let server_addr: SocketAddr = "127.0.0.1:35711".parse().unwrap();
        let mut server = QuicTransport::listen(server_addr).expect("listen");

        // Build a *default* (production) client. This must NOT trust the
        // server's self-signed cert.
        let mut client = QuicTransport::client().expect("client");
        let _conn = client.connect(server_addr).expect("connect issue");

        // Drive both ends. The client's handshake should fail; the
        // transport surfaces this as a `Disconnected { reason: Lost(_) }`.
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut events_client: Vec<TransportEvent<QuicConnId>> = Vec::new();
        let mut events_server: Vec<TransportEvent<QuicConnId>> = Vec::new();
        let mut handshake_failed = false;
        while Instant::now() < deadline && !handshake_failed {
            let mut buf_c = Vec::new();
            let mut ctx_c = TransportContext::new(&mut buf_c, Duration::from_millis(0));
            client.poll(&mut ctx_c);
            for ev in buf_c.drain(..) {
                if matches!(&ev, TransportEvent::Disconnected { .. }) {
                    handshake_failed = true;
                }
                if matches!(&ev, TransportEvent::Connected { .. }) {
                    panic!(
                        "default QuicTransport::client() accepted a self-signed peer cert; \
                         this means NoVerify (or an equivalent insecure verifier) is still in \
                         place -- W9 S-C1 regression"
                    );
                }
                events_client.push(ev);
            }
            let mut buf_s = Vec::new();
            let mut ctx_s = TransportContext::new(&mut buf_s, Duration::from_millis(0));
            server.poll(&mut ctx_s);
            events_server.extend(buf_s);
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            handshake_failed,
            "default client should have observed a Disconnected event from the failed \
             handshake against a self-signed peer; saw client events={events_client:?}, \
             server events={events_server:?}"
        );
    }

    /// The insecure variant (`client_with_insecure_verifier`) trusts the
    /// self-signed peer. This is the "fall-back for tests/dev" path; we
    /// verify it still works so harnesses and the smoke example keep
    /// functioning.
    #[test]
    fn insecure_client_accepts_self_signed_server() {
        use std::time::{Duration, Instant};

        let server_addr: SocketAddr = "127.0.0.1:35712".parse().unwrap();
        let mut server = QuicTransport::listen(server_addr).expect("listen");

        let mut client = QuicTransport::client_with_insecure_verifier().expect("insecure client");
        let _conn = client.connect(server_addr).expect("connect issue");

        let deadline = Instant::now() + Duration::from_secs(5);
        let mut connected = false;
        while Instant::now() < deadline && !connected {
            let mut buf_c = Vec::new();
            let mut ctx_c = TransportContext::new(&mut buf_c, Duration::from_millis(0));
            client.poll(&mut ctx_c);
            for ev in &buf_c {
                if matches!(ev, TransportEvent::Connected { .. }) {
                    connected = true;
                }
            }
            let mut buf_s = Vec::new();
            let mut ctx_s = TransportContext::new(&mut buf_s, Duration::from_millis(0));
            server.poll(&mut ctx_s);
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            connected,
            "insecure client should accept the self-signed peer cert"
        );
    }
}

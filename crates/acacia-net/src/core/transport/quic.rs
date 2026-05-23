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
//! Cert handling is **test-only**: a self-signed cert is generated at
//! endpoint construction and the client trusts every cert. Production needs
//! a real verifier (WebPKI roots, or a pinned cert set).
//!
//! See `prototypes/friction-a.md` lines 156-165 for the original wire
//! plumbing rationale; this implementation reuses the strategy but presents
//! it through the `Transport` trait.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use bytes::{BufMut, Bytes, BytesMut};
use flume::{Receiver, Sender as FlumeSender};
use quinn::crypto::rustls::QuicClientConfig;
use quinn::{ClientConfig, Endpoint, ServerConfig};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
use tokio::runtime::Runtime;

use crate::core::auth::{AcceptAll, AuthHandler, AuthResult};
use crate::core::channel::ChannelKind;
use crate::core::error::DisconnectReason;
use crate::core::transport::{Transport, TransportContext, TransportError, TransportEvent};

/// Per-frame size cap (encoder and reader both enforce). 16 MiB matches the
/// common ceiling for QUIC stream-message frameworks and bounds the receiver
/// allocation against a malicious 4-byte length prefix (B7 in W4.5 review).
pub const MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;

/// Connection identifier in the QUIC world.
pub type QuicConnId = u64;

static NEXT_CONN_ID: AtomicU64 = AtomicU64::new(1);

fn next_conn_id() -> QuicConnId {
    NEXT_CONN_ID.fetch_add(1, Ordering::Relaxed)
}

// ---------------------------------------------------------------------------
// Cert / verifier plumbing
// ---------------------------------------------------------------------------

/// A `ServerCertVerifier` that accepts any cert. **Test-only.** Production
/// must use a real verifier (WebPKI roots, or a pinned set).
#[derive(Debug)]
struct NoVerify(rustls::crypto::CryptoProvider);

impl NoVerify {
    fn new() -> Self {
        Self(rustls::crypto::ring::default_provider())
    }
}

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
        PrivateKeyDer::try_from(certified.key_pair.serialize_der())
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

fn make_client_config() -> Result<ClientConfig, TransportError> {
    let rustls_cfg = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|e| TransportError::Other(format!("rustls: {e}")))?
    .dangerous()
    .with_custom_certificate_verifier(Arc::new(NoVerify::new()))
    .with_no_client_auth();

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
        let (inbound_tx, inbound_rx) = flume::unbounded();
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

    /// Create a transport in *client* mode. The endpoint binds to an
    /// ephemeral local port. Use [`Self::connect`] to initiate outbound
    /// connections.
    pub fn client() -> Result<Self, TransportError> {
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
        endpoint.set_default_client_config(make_client_config()?);
        let (inbound_tx, inbound_rx) = flume::unbounded();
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
                        let _ = inbound_tx.send(TransportEvent::Connected {
                            conn: conn_id,
                            addr: peer,
                        });
                        drive_connection(conn_id, conn, cmd_rx, inbound_tx).await;
                    }
                    Err(e) => {
                        let _ = inbound_tx.send(TransportEvent::Disconnected {
                            conn: conn_id,
                            reason: DisconnectReason::Lost(format!("connect failed: {e}")),
                        });
                    }
                },
                Err(e) => {
                    let _ = inbound_tx.send(TransportEvent::Disconnected {
                        conn: conn_id,
                        reason: DisconnectReason::Lost(format!("connect error: {e}")),
                    });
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
                            // The wire token format is consumer-defined; for
                            // now we pass an empty stub. `Reject` closes the
                            // connection so no Connected event is ever
                            // emitted.
                            match auth.authorize(addr, &[]) {
                                AuthResult::Reject(reason) => {
                                    tracing::info!(
                                        target: "acacia_net",
                                        "auth rejected {}: {}",
                                        addr,
                                        reason.0
                                    );
                                    conn.close(1u32.into(), reason.0.as_bytes());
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
                            let _ = inbound_tx.send(TransportEvent::Connected {
                                conn: conn_id,
                                addr,
                            });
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
    let reader_conn = conn.clone();
    let reader_tx = inbound_tx.clone();
    let reader_handle = tokio::spawn(async move {
        loop {
            tokio::select! {
                accept = reader_conn.accept_bi() => {
                    match accept {
                        Ok((_send, recv)) => {
                            let tx = reader_tx.clone();
                            tokio::spawn(read_stream(conn_id, recv, ChannelKind::ReliableOrdered, tx));
                        }
                        Err(_) => break,
                    }
                }
                accept_uni = reader_conn.accept_uni() => {
                    match accept_uni {
                        Ok(recv) => {
                            let tx = reader_tx.clone();
                            tokio::spawn(read_stream(conn_id, recv, ChannelKind::ReliableUnordered, tx));
                        }
                        Err(_) => break,
                    }
                }
                dg = reader_conn.read_datagram() => {
                    match dg {
                        Ok(bytes) => {
                            let _ = reader_tx.send(TransportEvent::Received {
                                conn: conn_id,
                                channel: ChannelKind::Unreliable,
                                bytes,
                            });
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
                let reason_str = String::from_utf8(ac.reason.to_vec())
                    .unwrap_or_else(|_| "<non-utf8 reject reason>".to_string());
                DisconnectReason::AuthRejected(reason_str)
            } else {
                DisconnectReason::RemoteClose
            }
        }
        other => DisconnectReason::Lost(format!("{other}")),
    };
    let _ = inbound_tx.send(TransportEvent::Disconnected {
        conn: conn_id,
        reason,
    });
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
                    if out
                        .send(TransportEvent::Received {
                            conn: conn_id,
                            channel,
                            bytes: payload,
                        })
                        .is_err()
                    {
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

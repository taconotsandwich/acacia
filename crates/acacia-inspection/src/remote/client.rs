//! Background-threaded TCP and WebSocket [`crate::InspectionTransport`] client.

use std::collections::HashMap;
use std::io;
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::task::Waker;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::{InspectionReply, InspectionRequest, InspectionTransport, InspectionUnavailable, PlaySessionId};

use super::socket_io::{SingleReadStream, WireStream};
use super::wire::{
    InspectToken, MAX_FRAME_BYTES, MAX_HANDSHAKE_FRAME_BYTES, PROTOCOL_VERSION, RemoteEndpoint, RemoteWireError,
    WireMessage,
};

const IO_POLL_TICK: Duration = Duration::from_millis(15);
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);

/// Connection lifecycle state reported by [`RemoteInspectionClient`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ConnectionStatus {
    Connecting,
    Connected,
    Stalled,
    Refused,
    Disconnected,
}

/// Timeout and reconnect configuration for [`RemoteInspectionClient`].
#[derive(Clone, Debug)]
pub struct RemoteClientOptions {
    pub connect_timeout: Duration,
    pub request_timeout: Duration,
    pub stall_timeout: Duration,
    pub keepalive_interval: Duration,
    pub reconnect_interval: Option<Duration>,
}

impl Default for RemoteClientOptions {
    fn default() -> Self {
        Self {
            connect_timeout: Duration::from_secs(3),
            request_timeout: Duration::from_secs(5),
            stall_timeout: Duration::from_secs(2),
            keepalive_interval: Duration::from_millis(500),
            reconnect_interval: None,
        }
    }
}

impl RemoteClientOptions {
    pub fn with_connect_timeout(mut self, timeout: Duration) -> Self {
        self.connect_timeout = timeout;
        self
    }

    pub fn with_request_timeout(mut self, timeout: Duration) -> Self {
        self.request_timeout = timeout;
        self
    }

    pub fn with_stall_timeout(mut self, timeout: Duration) -> Self {
        self.stall_timeout = timeout;
        self
    }

    pub fn with_keepalive_interval(mut self, interval: Duration) -> Self {
        self.keepalive_interval = interval;
        self
    }

    pub fn with_reconnect(mut self, interval: Duration) -> Self {
        self.reconnect_interval = Some(interval);
        self
    }
}

/// Non-blocking handle for an in-flight capture or command sent via [`RemoteInspectionClient`].
pub struct PendingReply {
    seq: u64,
    rx: Receiver<InspectionReply>,
}

impl PendingReply {
    /// Wire sequence number assigned to this request.
    pub fn seq(&self) -> u64 {
        self.seq
    }

    /// Poll for completion without blocking.
    pub fn try_recv(&self) -> Result<Option<InspectionReply>, InspectionUnavailable> {
        match self.rx.try_recv() {
            Ok(reply) => Ok(Some(reply)),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err(InspectionUnavailable::SessionEnded {
                detail: "remote inspection client closed before reply arrived".to_owned(),
            }),
        }
    }

    /// Block up to `timeout` waiting for the reply.
    pub fn recv_timeout(&self, timeout: Duration) -> InspectionReply {
        match self.rx.recv_timeout(timeout) {
            Ok(reply) => reply,
            Err(RecvTimeoutError::Timeout) => Err(InspectionUnavailable::SessionEnded {
                detail: "remote inspection request timed out".to_owned(),
            }),
            Err(RecvTimeoutError::Disconnected) => Err(InspectionUnavailable::SessionEnded {
                detail: "remote inspection client closed before reply arrived".to_owned(),
            }),
        }
    }
}

enum ClientCommand {
    Capture {
        seq: u64,
        request: InspectionRequest,
        reply_tx: Sender<InspectionReply>,
    },
    Command {
        seq: u64,
        request: InspectionRequest,
        reply_tx: Sender<InspectionReply>,
    },
}

struct SharedClientState {
    status: Mutex<ConnectionStatus>,
    session: Mutex<Option<PlaySessionId>>,
    last_error: Mutex<Option<String>>,
    waker: Mutex<Option<Waker>>,
    auth_refused: AtomicBool,
    stop: AtomicBool,
    next_seq: AtomicU64,
}

impl SharedClientState {
    fn set_state(&self, status: ConnectionStatus, session: Option<PlaySessionId>, err: Option<String>) {
        let changed = {
            let mut current = self.session.lock().unwrap_or_else(|e| e.into_inner());
            let changed = *current != session;
            *current = session;
            changed
        };
        *self.last_error.lock().unwrap_or_else(|e| e.into_inner()) = err;
        *self.status.lock().unwrap_or_else(|e| e.into_inner()) = status;
        if changed {
            self.wake();
        }
    }

    fn set_status_only(&self, status: ConnectionStatus) {
        *self.status.lock().unwrap_or_else(|e| e.into_inner()) = status;
    }

    fn set_waker(&self, waker: Waker) {
        *self.waker.lock().unwrap_or_else(|e| e.into_inner()) = Some(waker);
        let has_session = self.session.lock().unwrap_or_else(|e| e.into_inner()).is_some();
        if has_session {
            self.wake();
        }
    }

    fn wake(&self) {
        let waker = self.waker.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

/// Authenticated remote inspection client implementing [`InspectionTransport`].
///
/// Its session follows the peer: a later `ServerHello` that names another
/// session, as a relay sends when the page behind it reloads, replaces the
/// session, and requests in flight to the old one end with
/// [`InspectionUnavailable::SessionEnded`].
pub struct RemoteInspectionClient {
    shared: Arc<SharedClientState>,
    cmd_tx: Sender<ClientCommand>,
    options: RemoteClientOptions,
    worker: Option<JoinHandle<()>>,
}

impl RemoteInspectionClient {
    /// Connect asynchronously on a background thread using default options.
    pub fn connect(endpoint: RemoteEndpoint, token: InspectToken) -> Self {
        Self::connect_with_options(endpoint, token, RemoteClientOptions::default())
    }

    /// Connect asynchronously on a background thread using custom timeouts and reconnect settings.
    pub fn connect_with_options(endpoint: RemoteEndpoint, token: InspectToken, options: RemoteClientOptions) -> Self {
        let shared = Arc::new(SharedClientState {
            status: Mutex::new(ConnectionStatus::Connecting),
            session: Mutex::new(None),
            last_error: Mutex::new(None),
            waker: Mutex::new(None),
            auth_refused: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            next_seq: AtomicU64::new(1),
        });
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let worker_shared = Arc::clone(&shared);
        let worker_options = options.clone();
        let worker = std::thread::Builder::new()
            .name("acacia-inspect-client".to_owned())
            .spawn(move || run_client_worker(endpoint, token, worker_options, worker_shared, cmd_rx))
            .expect("spawn remote inspection client worker");
        Self {
            shared,
            cmd_tx,
            options,
            worker: Some(worker),
        }
    }

    pub fn status(&self) -> ConnectionStatus {
        *self.shared.status.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn last_error(&self) -> Option<String> {
        self.shared.last_error.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Returns `true` when the server explicitly rejected authentication (token or protocol mismatch).
    pub fn is_auth_refused(&self) -> bool {
        self.shared.auth_refused.load(Ordering::Relaxed)
    }

    pub fn options(&self) -> &RemoteClientOptions {
        &self.options
    }

    /// Wait up to `timeout` until handshake finishes and a [`PlaySessionId`] is received.
    pub fn wait_connected(&self, timeout: Duration) -> Result<PlaySessionId, InspectionUnavailable> {
        let deadline = Instant::now() + timeout;
        loop {
            match self.status() {
                ConnectionStatus::Connected | ConnectionStatus::Stalled => {
                    if let Some(session) = self.session() {
                        return Ok(session);
                    }
                }
                ConnectionStatus::Refused | ConnectionStatus::Disconnected => {
                    return Err(InspectionUnavailable::SessionEnded {
                        detail: self
                            .last_error()
                            .unwrap_or_else(|| "remote inspection connection unavailable".to_owned()),
                    });
                }
                ConnectionStatus::Connecting => {}
            }
            if Instant::now() >= deadline {
                return Err(InspectionUnavailable::SessionEnded {
                    detail: "timed out waiting for remote inspection connection".to_owned(),
                });
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Queue a capture without blocking the caller thread.
    pub fn try_capture(&self, request: InspectionRequest) -> Result<PendingReply, InspectionUnavailable> {
        self.enqueue(true, request)
    }

    /// Queue a command without blocking the caller thread.
    pub fn try_command(&self, request: InspectionRequest) -> Result<PendingReply, InspectionUnavailable> {
        self.enqueue(false, request)
    }

    fn enqueue(&self, is_capture: bool, request: InspectionRequest) -> Result<PendingReply, InspectionUnavailable> {
        match self.status() {
            ConnectionStatus::Refused => {
                return Err(InspectionUnavailable::SessionEnded {
                    detail: self
                        .last_error()
                        .unwrap_or_else(|| "remote inspection connection refused".to_owned()),
                });
            }
            ConnectionStatus::Disconnected if self.options.reconnect_interval.is_none() => {
                return Err(InspectionUnavailable::SessionEnded {
                    detail: self
                        .last_error()
                        .unwrap_or_else(|| "remote inspection disconnected".to_owned()),
                });
            }
            _ => {}
        }
        let seq = self.shared.next_seq.fetch_add(1, Ordering::Relaxed);
        let (reply_tx, rx) = mpsc::channel();
        let cmd = if is_capture {
            ClientCommand::Capture { seq, request, reply_tx }
        } else {
            ClientCommand::Command { seq, request, reply_tx }
        };
        self.cmd_tx.send(cmd).map_err(|_| InspectionUnavailable::SessionEnded {
            detail: "remote inspection client worker stopped".to_owned(),
        })?;
        Ok(PendingReply { seq, rx })
    }
}

impl InspectionTransport for RemoteInspectionClient {
    fn session(&self) -> Option<PlaySessionId> {
        *self.shared.session.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn set_waker(&self, waker: Waker) {
        self.shared.set_waker(waker);
    }

    fn capture(&mut self, request: InspectionRequest) -> InspectionReply {
        let start = Instant::now();
        if self.status() == ConnectionStatus::Connecting {
            let _ = self.wait_connected(self.options.request_timeout);
        }
        let remaining = self.options.request_timeout.saturating_sub(start.elapsed());
        let pending = self.try_capture(request)?;
        pending.recv_timeout(remaining)
    }

    fn command(&mut self, request: InspectionRequest) -> InspectionReply {
        let start = Instant::now();
        if self.status() == ConnectionStatus::Connecting {
            let _ = self.wait_connected(self.options.request_timeout);
        }
        let remaining = self.options.request_timeout.saturating_sub(start.elapsed());
        let pending = self.try_command(request)?;
        pending.recv_timeout(remaining)
    }
}

impl Drop for RemoteInspectionClient {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        self.shared.set_state(ConnectionStatus::Disconnected, None, None);
    }
}

enum DialOutcome {
    Stopped,
    Connected { stream: WireStream, session: PlaySessionId },
    AuthRejected(String),
    ConnectionRefused(String),
    Failed(String),
}

/// Why a connection ended other than by the client stopping.
enum ConnectionLost {
    /// The connection broke.
    Broken(String),
    /// The peer sent a `ServerHello` that fails `check_server_hello`.
    Refused(String),
}

fn run_client_worker(
    endpoint: RemoteEndpoint,
    token: InspectToken,
    options: RemoteClientOptions,
    shared: Arc<SharedClientState>,
    cmd_rx: Receiver<ClientCommand>,
) {
    while !shared.stop.load(Ordering::Relaxed) {
        shared.auth_refused.store(false, Ordering::Relaxed);
        shared.set_state(ConnectionStatus::Connecting, None, None);
        match dial_and_handshake(&endpoint, &token, &options, &shared) {
            DialOutcome::Stopped => return,
            DialOutcome::Connected { stream, session } => {
                shared.set_state(ConnectionStatus::Connected, Some(session), None);
                match pump_connected(stream, session, &options, &shared, &cmd_rx) {
                    Ok(()) => shared.set_state(ConnectionStatus::Disconnected, None, None),
                    Err(ConnectionLost::Broken(err)) => {
                        if !shared.stop.load(Ordering::Relaxed) {
                            shared.set_state(ConnectionStatus::Disconnected, None, Some(err));
                        }
                    }
                    Err(ConnectionLost::Refused(reason)) => {
                        refuse(&shared, &cmd_rx, reason);
                        return;
                    }
                }
            }
            DialOutcome::AuthRejected(reason) => {
                refuse(&shared, &cmd_rx, reason);
                return;
            }
            DialOutcome::ConnectionRefused(reason) => {
                drain_queued_errors(&cmd_rx, &reason);
                shared.set_state(ConnectionStatus::Refused, None, Some(reason));
            }
            DialOutcome::Failed(reason) => {
                drain_queued_errors(&cmd_rx, &reason);
                shared.set_state(ConnectionStatus::Disconnected, None, Some(reason));
            }
        }
        if shared.stop.load(Ordering::Relaxed) {
            return;
        }
        let Some(interval) = options.reconnect_interval else {
            return;
        };
        sleep_interruptible(interval, &shared.stop);
    }
}

fn dial_and_handshake(
    endpoint: &RemoteEndpoint,
    token: &InspectToken,
    options: &RemoteClientOptions,
    shared: &SharedClientState,
) -> DialOutcome {
    let mut stream = match open_wire_stream(endpoint, options.connect_timeout) {
        Ok(stream) => stream,
        Err(RemoteWireError::IO(err)) if err.kind() == io::ErrorKind::ConnectionRefused => {
            return DialOutcome::ConnectionRefused(err.to_string());
        }
        Err(err) => return DialOutcome::Failed(err.to_string()),
    };
    if shared.stop.load(Ordering::Relaxed) {
        return DialOutcome::Stopped;
    }
    if let Err(err) = stream.configure_timeouts(IO_POLL_TICK, WRITE_TIMEOUT) {
        return DialOutcome::Failed(err.to_string());
    }
    let hello = WireMessage::ClientHello {
        protocol_version: PROTOCOL_VERSION,
        token: *token.as_bytes(),
    };
    if let Err(err) = stream.send(&hello) {
        return DialOutcome::Failed(err.to_string());
    }
    let started = Instant::now();
    let deadline = started + options.connect_timeout;
    loop {
        if shared.stop.load(Ordering::Relaxed) {
            return DialOutcome::Stopped;
        }
        match stream.poll_recv(MAX_HANDSHAKE_FRAME_BYTES) {
            Ok(Some(WireMessage::ServerHello {
                protocol_version,
                session,
            })) => {
                return match check_server_hello(protocol_version, session) {
                    Ok(session) => DialOutcome::Connected { stream, session },
                    Err(reason) => DialOutcome::AuthRejected(reason),
                };
            }
            Ok(Some(WireMessage::AuthRejected { reason })) => {
                return DialOutcome::AuthRejected(reason);
            }
            Ok(Some(other)) => {
                return DialOutcome::Failed(format!("unexpected handshake frame: {other:?}"));
            }
            Ok(None) => {
                let now = Instant::now();
                if now >= deadline {
                    return DialOutcome::Failed("handshake timed out".to_owned());
                }
                if now.saturating_duration_since(started) >= options.stall_timeout {
                    shared.set_status_only(ConnectionStatus::Stalled);
                }
            }
            Err(err) => return DialOutcome::Failed(err.to_string()),
        }
    }
}

/// The session a `ServerHello` names, if the client takes its protocol
/// version. Every `ServerHello` passes this check: the one that ends the
/// handshake, and any later one, which a relay sends when the player behind it
/// is replaced.
fn check_server_hello(protocol_version: u16, session: PlaySessionId) -> Result<PlaySessionId, String> {
    if protocol_version == PROTOCOL_VERSION {
        Ok(session)
    } else {
        Err(format!("unsupported protocol version {protocol_version}"))
    }
}

/// Marks the client refused and fails its queued requests with `reason`, when
/// the peer refused the client's hello or the client refused the peer's. The
/// worker returns after it, so no reconnect follows.
fn refuse(shared: &SharedClientState, cmd_rx: &Receiver<ClientCommand>, reason: String) {
    drain_queued_errors(cmd_rx, &reason);
    shared.auth_refused.store(true, Ordering::Relaxed);
    shared.set_state(ConnectionStatus::Refused, None, Some(reason));
}

fn open_wire_stream(endpoint: &RemoteEndpoint, timeout: Duration) -> Result<WireStream, RemoteWireError> {
    match endpoint {
        RemoteEndpoint::Tcp(addr) => {
            let stream = TcpStream::connect_timeout(addr, timeout)?;
            Ok(WireStream::from_tcp(stream))
        }
        RemoteEndpoint::WebSocket(url) => {
            let addrs = resolve_ws_socket_addrs(url)?;
            let stream = connect_any_socket_addr(&addrs, timeout)?;
            stream.set_read_timeout(Some(timeout))?;
            stream.set_write_timeout(Some(WRITE_TIMEOUT))?;
            let (socket, _) = tungstenite::client(url.as_str(), SingleReadStream::new(stream))
                .map_err(|err| RemoteWireError::Codec(err.to_string()))?;
            Ok(WireStream::from_websocket(socket))
        }
    }
}

fn resolve_ws_socket_addrs(url: &str) -> Result<Vec<SocketAddr>, RemoteWireError> {
    let rest = url
        .strip_prefix("ws://")
        .or_else(|| url.strip_prefix("wss://"))
        .ok_or_else(|| RemoteWireError::InvalidEndpoint(url.to_owned(), "expected ws:// or wss://".to_owned()))?;
    let host_port = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let addrs: Vec<SocketAddr> = host_port
        .to_socket_addrs()
        .map_err(|err| RemoteWireError::InvalidEndpoint(url.to_owned(), err.to_string()))?
        .collect();
    if addrs.is_empty() {
        return Err(RemoteWireError::InvalidEndpoint(
            url.to_owned(),
            "address did not resolve".to_owned(),
        ));
    }
    Ok(addrs)
}

fn connect_any_socket_addr(addrs: &[SocketAddr], timeout: Duration) -> Result<TcpStream, RemoteWireError> {
    let mut last_err = None;
    for addr in addrs {
        match TcpStream::connect_timeout(addr, timeout) {
            Ok(stream) => return Ok(stream),
            Err(err) => last_err = Some(err),
        }
    }
    Err(RemoteWireError::IO(last_err.unwrap_or_else(|| {
        io::Error::new(io::ErrorKind::AddrNotAvailable, "no resolved addresses")
    })))
}

struct InFlight {
    sent_at: Instant,
    reply_tx: Sender<InspectionReply>,
}

/// Relays requests and replies on a connection whose handshake opened
/// `session`, until the connection ends.
fn pump_connected(
    mut stream: WireStream,
    mut session: PlaySessionId,
    options: &RemoteClientOptions,
    shared: &SharedClientState,
    cmd_rx: &Receiver<ClientCommand>,
) -> Result<(), ConnectionLost> {
    let mut in_flight: HashMap<u64, InFlight> = HashMap::new();
    let mut last_activity = Instant::now();
    let mut last_ping_sent = None::<Instant>;
    let mut ping_seq = 1u64;

    loop {
        if shared.stop.load(Ordering::Relaxed) {
            fail_in_flight(&mut in_flight, "remote inspection client stopped");
            return Ok(());
        }

        loop {
            match cmd_rx.try_recv() {
                Ok(ClientCommand::Capture { seq, request, reply_tx }) => {
                    let msg = WireMessage::Capture { seq, request };
                    if let Err(err) = stream.send(&msg) {
                        let detail = err.to_string();
                        let _ = reply_tx.send(Err(InspectionUnavailable::SessionEnded { detail: detail.clone() }));
                        fail_in_flight(&mut in_flight, &detail);
                        return Err(ConnectionLost::Broken(detail));
                    }
                    in_flight.insert(
                        seq,
                        InFlight {
                            sent_at: Instant::now(),
                            reply_tx,
                        },
                    );
                }
                Ok(ClientCommand::Command { seq, request, reply_tx }) => {
                    let msg = WireMessage::Command { seq, request };
                    if let Err(err) = stream.send(&msg) {
                        let detail = err.to_string();
                        let _ = reply_tx.send(Err(InspectionUnavailable::SessionEnded { detail: detail.clone() }));
                        fail_in_flight(&mut in_flight, &detail);
                        return Err(ConnectionLost::Broken(detail));
                    }
                    in_flight.insert(
                        seq,
                        InFlight {
                            sent_at: Instant::now(),
                            reply_tx,
                        },
                    );
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    fail_in_flight(&mut in_flight, "remote inspection client dropped");
                    return Ok(());
                }
            }
        }

        match stream.poll_recv(MAX_FRAME_BYTES) {
            Ok(Some(WireMessage::Reply { seq, reply })) => {
                last_activity = Instant::now();
                last_ping_sent = None;
                shared.set_status_only(ConnectionStatus::Connected);
                if let Some(entry) = in_flight.remove(&seq) {
                    let _ = entry.reply_tx.send(reply);
                }
            }
            Ok(Some(WireMessage::Pong { .. })) => {
                last_activity = Instant::now();
                last_ping_sent = None;
                shared.set_status_only(ConnectionStatus::Connected);
            }
            Ok(Some(WireMessage::Ping { seq })) => {
                last_activity = Instant::now();
                stream
                    .send(&WireMessage::Pong { seq })
                    .map_err(|e| ConnectionLost::Broken(e.to_string()))?;
            }
            Ok(Some(WireMessage::ServerHello {
                protocol_version,
                session: next,
            })) => {
                last_activity = Instant::now();
                last_ping_sent = None;
                let next = match check_server_hello(protocol_version, next) {
                    Ok(next) => next,
                    Err(reason) => {
                        fail_in_flight(&mut in_flight, &reason);
                        return Err(ConnectionLost::Refused(reason));
                    }
                };
                if next == session {
                    shared.set_status_only(ConnectionStatus::Connected);
                } else {
                    // The session is published before the requests to the old
                    // one fail, so a caller that sees the failure reads the
                    // session that replaced it.
                    shared.set_state(ConnectionStatus::Connected, Some(next), None);
                    let reason = format!("play session {session} was replaced by play session {next}");
                    fail_in_flight(&mut in_flight, &reason);
                    session = next;
                }
            }
            Ok(Some(_)) => {}
            Ok(None) => {}
            Err(err) => {
                let detail = err.to_string();
                fail_in_flight(&mut in_flight, &detail);
                return Err(ConnectionLost::Broken(detail));
            }
        }

        let now = Instant::now();
        let oldest_request_wait = in_flight
            .values()
            .map(|entry| now.saturating_duration_since(entry.sent_at))
            .max();
        let stalled_by_request = oldest_request_wait.is_some_and(|w| w >= options.stall_timeout);
        let stalled_by_ping =
            last_ping_sent.is_some_and(|sent| now.saturating_duration_since(sent) >= options.stall_timeout);
        if stalled_by_request || stalled_by_ping {
            shared.set_status_only(ConnectionStatus::Stalled);
        }
        // Pings go on while a request waits: on a link that died without a
        // close, nothing fails until something is written.
        if now.saturating_duration_since(last_activity) >= options.keepalive_interval && last_ping_sent.is_none() {
            let seq = ping_seq;
            ping_seq = ping_seq.wrapping_add(1);
            if let Err(err) = stream.send(&WireMessage::Ping { seq }) {
                let detail = err.to_string();
                fail_in_flight(&mut in_flight, &detail);
                return Err(ConnectionLost::Broken(detail));
            }
            last_ping_sent = Some(now);
        }
    }
}

fn fail_in_flight(in_flight: &mut HashMap<u64, InFlight>, reason: &str) {
    for (_, entry) in in_flight.drain() {
        let _ = entry.reply_tx.send(Err(InspectionUnavailable::SessionEnded {
            detail: reason.to_owned(),
        }));
    }
}

fn drain_queued_errors(cmd_rx: &Receiver<ClientCommand>, reason: &str) {
    while let Ok(cmd) = cmd_rx.try_recv() {
        let tx = match cmd {
            ClientCommand::Capture { reply_tx, .. } | ClientCommand::Command { reply_tx, .. } => reply_tx,
        };
        let _ = tx.send(Err(InspectionUnavailable::SessionEnded {
            detail: reason.to_owned(),
        }));
    }
}

fn sleep_interruptible(duration: Duration, stop: &AtomicBool) {
    let deadline = Instant::now() + duration;
    while !stop.load(Ordering::Relaxed) {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        std::thread::sleep(remaining.min(Duration::from_millis(20)));
    }
}

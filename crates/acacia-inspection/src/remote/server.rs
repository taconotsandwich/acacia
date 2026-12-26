//! Opt-in authenticated TCP and WebSocket server + world-thread drain helper.

use std::collections::VecDeque;
use std::io;
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use acacia_app::FrameDemand;
use acacia_ecs::World;
use thiserror::Error;

use crate::{InspectionRegistry, InspectionReply, InspectionRequest, InspectionUnavailable, PlaySessionId};

use super::socket_io::{SingleReadStream, WireStream};
use super::wire::{
    ENDPOINT_LOG_PREFIX, InspectToken, MAX_FRAME_BYTES, MAX_HANDSHAKE_FRAME_BYTES, PROTOCOL_VERSION, RemoteEndpoint,
    RemoteWireError, WireMessage, parse_inspect_socket_addr,
};

const ACCEPT_POLL_TICK: Duration = Duration::from_millis(15);
const ACCEPT_RETRY_DELAY: Duration = Duration::from_millis(100);
const IO_POLL_TICK: Duration = Duration::from_millis(15);
pub(crate) const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(3);
pub(crate) const IDLE_TIMEOUT: Duration = Duration::from_secs(30);
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
const DEFAULT_MAX_QUEUE: usize = 256;
pub(crate) const MAX_HANDSHAKES: usize = 8;
pub(crate) const MAX_CONNECTIONS: usize = 16;

#[derive(Clone, Copy, Debug)]
pub(crate) struct ServerLimits {
    pub(crate) max_handshakes: usize,
    pub(crate) max_connections: usize,
    pub(crate) handshake_timeout: Duration,
    pub(crate) idle_timeout: Duration,
}

impl Default for ServerLimits {
    fn default() -> Self {
        Self {
            max_handshakes: MAX_HANDSHAKES,
            max_connections: MAX_CONNECTIONS,
            handshake_timeout: HANDSHAKE_TIMEOUT,
            idle_timeout: IDLE_TIMEOUT,
        }
    }
}

#[derive(Default)]
struct ConnectionCounts {
    handshakes: usize,
    sessions: usize,
    #[cfg(test)]
    peak_workers: usize,
}

#[cfg(test)]
impl ConnectionCounts {
    fn record_peak(&mut self) {
        let active = self.handshakes + self.sessions;
        if active > self.peak_workers {
            self.peak_workers = active;
        }
    }
}

/// Configuration for [`RemoteInspectionServer`].
#[derive(Clone, Debug)]
pub struct RemoteInspectConfig {
    pub listen_addr: SocketAddr,
    pub token: InspectToken,
    pub max_queue: usize,
}

impl RemoteInspectConfig {
    pub fn new(listen_addr: SocketAddr, token: InspectToken) -> Self {
        Self {
            listen_addr,
            token,
            max_queue: DEFAULT_MAX_QUEUE,
        }
    }

    /// Resolve server settings from optional `ACACIA_INSPECT_LISTEN` and `ACACIA_INSPECT_TOKEN` strings.
    /// Returns `Ok(None)` when `listen_var` is `None` or empty so remote inspection stays inert by default.
    pub fn from_env(listen_var: Option<&str>, token_var: Option<&str>) -> Result<Option<Self>, RemoteWireError> {
        let Some(raw_listen) = listen_var.map(str::trim).filter(|s| !s.is_empty()) else {
            return Ok(None);
        };
        let listen_addr = parse_inspect_socket_addr(Some(raw_listen))?;
        let token = match token_var.map(str::trim).filter(|s| !s.is_empty()) {
            Some(hex) => InspectToken::from_hex(hex)?,
            None => InspectToken::generate(),
        };
        Ok(Some(Self::new(listen_addr, token)))
    }
}

/// Parse an optional CLI `--inspect [addr:port]` value into a [`SocketAddr`].
pub fn parse_inspect_arg(spec: Option<&str>) -> Result<SocketAddr, RemoteWireError> {
    parse_inspect_socket_addr(spec)
}

#[derive(Debug, Error)]
pub enum RemoteServerError {
    #[error("failed to bind remote inspection listener on {addr}: {source}")]
    Bind { addr: SocketAddr, source: io::Error },
    #[error(transparent)]
    Wire(#[from] RemoteWireError),
}

type WakerCallback = Arc<dyn Fn() + Send + Sync>;

struct QueuedRequest {
    is_command: bool,
    request: InspectionRequest,
    reply_tx: Sender<QueuedOutcome>,
}

struct QueuedOutcome {
    reply: InspectionReply,
}

struct ServerShared {
    session: PlaySessionId,
    token: InspectToken,
    max_queue: usize,
    limits: ServerLimits,
    counts: Mutex<ConnectionCounts>,
    queue: Mutex<VecDeque<QueuedRequest>>,
    waker: Mutex<Option<WakerCallback>>,
    stop: AtomicBool,
}

impl ServerShared {
    fn wake(&self) {
        if let Some(waker) = self.waker.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            waker();
        }
    }

    fn enqueue(&self, req: QueuedRequest) -> Result<(), QueuedRequest> {
        let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        if queue.len() >= self.max_queue {
            return Err(req);
        }
        queue.push_back(req);
        drop(queue);
        self.wake();
        Ok(())
    }
}

struct ServerInner {
    local_addr: SocketAddr,
    shared: Arc<ServerShared>,
    registry: Mutex<InspectionRegistry>,
    accept_thread: Mutex<Option<JoinHandle<()>>>,
}

impl Drop for ServerInner {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl ServerInner {
    fn shutdown(&self) {
        if self.shared.stop.swap(true, Ordering::Relaxed) {
            return;
        }
        if let Ok(mut guard) = self.shared.queue.lock() {
            while let Some(item) = guard.pop_front() {
                let _ = item.reply_tx.send(QueuedOutcome {
                    reply: Err(InspectionUnavailable::SessionEnded {
                        detail: "remote inspection server shut down".to_owned(),
                    }),
                });
            }
        }
        if let Some(handle) = self.accept_thread.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = handle.join();
        }
    }
}

/// Authenticated TCP and WebSocket remote inspection server drained against a [`World`].
#[derive(Clone)]
pub struct RemoteInspectionServer {
    inner: Arc<ServerInner>,
}

impl acacia_ecs::Resource for RemoteInspectionServer {}

impl RemoteInspectionServer {
    /// Bind the remote inspection listener using `registry` and `session`.
    pub fn bind(
        config: RemoteInspectConfig,
        session: PlaySessionId,
        registry: InspectionRegistry,
    ) -> Result<Self, RemoteServerError> {
        Self::bind_with_limits(config, session, registry, ServerLimits::default())
    }

    pub(crate) fn bind_with_limits(
        config: RemoteInspectConfig,
        session: PlaySessionId,
        registry: InspectionRegistry,
        limits: ServerLimits,
    ) -> Result<Self, RemoteServerError> {
        let listener = TcpListener::bind(config.listen_addr).map_err(|source| RemoteServerError::Bind {
            addr: config.listen_addr,
            source,
        })?;
        let local_addr = listener.local_addr().map_err(|source| RemoteServerError::Bind {
            addr: config.listen_addr,
            source,
        })?;
        listener
            .set_nonblocking(true)
            .map_err(|source| RemoteServerError::Bind {
                addr: local_addr,
                source,
            })?;
        Ok(Self::serving_with_limits(
            config,
            session,
            registry,
            local_addr,
            limits,
            move || listener.accept().map(|(stream, _)| stream),
        ))
    }

    /// A server at `local_addr` that serves each connection `accept` gives.
    #[cfg(test)]
    pub(crate) fn serving(
        config: RemoteInspectConfig,
        session: PlaySessionId,
        registry: InspectionRegistry,
        local_addr: SocketAddr,
        accept: impl FnMut() -> io::Result<TcpStream> + Send + 'static,
    ) -> Self {
        Self::serving_with_limits(config, session, registry, local_addr, ServerLimits::default(), accept)
    }

    pub(crate) fn serving_with_limits(
        config: RemoteInspectConfig,
        session: PlaySessionId,
        registry: InspectionRegistry,
        local_addr: SocketAddr,
        limits: ServerLimits,
        accept: impl FnMut() -> io::Result<TcpStream> + Send + 'static,
    ) -> Self {
        let shared = Arc::new(ServerShared {
            session,
            token: config.token,
            max_queue: config.max_queue.max(1),
            limits,
            counts: Mutex::new(ConnectionCounts::default()),
            queue: Mutex::new(VecDeque::new()),
            waker: Mutex::new(None),
            stop: AtomicBool::new(false),
        });
        let thread_shared = Arc::clone(&shared);
        let accept_thread = std::thread::Builder::new()
            .name("acacia-inspect-listen".to_owned())
            .spawn(move || accept_loop(accept, thread_shared))
            .expect("spawn remote inspection listener");
        Self {
            inner: Arc::new(ServerInner {
                local_addr,
                shared,
                registry: Mutex::new(registry),
                accept_thread: Mutex::new(Some(accept_thread)),
            }),
        }
    }

    /// Bind using every inspection provider registered in `world`.
    pub fn bind_from_world(
        config: RemoteInspectConfig,
        session: PlaySessionId,
        world: &acacia_ecs::World,
    ) -> Result<Self, RemoteServerError> {
        Self::bind(config, session, InspectionRegistry::from_world(world))
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.inner.local_addr
    }

    pub fn endpoint(&self) -> RemoteEndpoint {
        RemoteEndpoint::Tcp(self.inner.local_addr)
    }

    pub fn token(&self) -> &InspectToken {
        &self.inner.shared.token
    }

    pub fn session(&self) -> PlaySessionId {
        self.inner.shared.session
    }

    /// Standard endpoint announcement string (`ACACIA_INSPECT_ENDPOINT <addr:port> <token>`).
    pub fn endpoint_announcement(&self) -> String {
        format!("{ENDPOINT_LOG_PREFIX} {} {}", self.local_addr(), self.token().to_hex())
    }

    /// Register a waker called whenever a new inspection request arrives.
    pub fn set_waker(&self, waker: impl Fn() + Send + Sync + 'static) {
        *self.inner.shared.waker.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(waker));
    }

    /// Wake the runtime's [`FrameDemand`] whenever remote inspection requests arrive.
    pub fn attach_frame_demand(&self, demand: FrameDemand) {
        self.set_waker(move || demand.request_update());
    }

    /// Answer only queued capture requests using a shared `&World` borrow (for paused frames).
    /// Command requests remain queued for the next [`Self::drain`] call.
    pub fn drain_captures(&self, world: &World, frame: u64) -> usize {
        let mut captures = Vec::new();
        {
            let mut queue = self.inner.shared.queue.lock().unwrap_or_else(|e| e.into_inner());
            let mut deferred = VecDeque::new();
            while let Some(item) = queue.pop_front() {
                if item.is_command {
                    deferred.push_back(item);
                } else {
                    captures.push(item);
                }
            }
            *queue = deferred;
        }
        if captures.is_empty() {
            return 0;
        }
        let registry = self.inner.registry.lock().unwrap_or_else(|e| e.into_inner());
        let session = Some(self.inner.shared.session);
        let count = captures.len();
        for item in captures {
            let reply = registry.answer_capture(session, frame, item.request, world);
            let _ = item.reply_tx.send(QueuedOutcome { reply });
        }
        count
    }

    /// Answer all queued capture and command requests against `&mut World`.
    pub fn drain(&self, world: &mut World, frame: u64) -> usize {
        let items: Vec<_> = {
            let mut queue = self.inner.shared.queue.lock().unwrap_or_else(|e| e.into_inner());
            queue.drain(..).collect()
        };
        if items.is_empty() {
            return 0;
        }
        let registry = self.inner.registry.lock().unwrap_or_else(|e| e.into_inner());
        let session = Some(self.inner.shared.session);
        let count = items.len();
        for item in items {
            let reply = if item.is_command {
                registry.answer_command(session, frame, item.request, world)
            } else {
                registry.answer_capture(session, frame, item.request, world)
            };
            let _ = item.reply_tx.send(QueuedOutcome { reply });
        }
        count
    }

    /// Stop accepting new connections and terminate active client threads.
    pub fn shutdown(&self) {
        self.inner.shutdown();
    }

    #[cfg(test)]
    pub(crate) fn pending_handshakes(&self) -> usize {
        self.inner
            .shared
            .counts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .handshakes
    }

    #[cfg(test)]
    pub(crate) fn active_sessions(&self) -> usize {
        self.inner
            .shared
            .counts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .sessions
    }

    #[cfg(test)]
    pub(crate) fn peak_workers(&self) -> usize {
        self.inner
            .shared
            .counts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .peak_workers
    }
}

enum PermitStage {
    Handshake,
    Session,
}

struct ConnectionPermit {
    shared: Arc<ServerShared>,
    stage: PermitStage,
}

impl ConnectionPermit {
    fn try_acquire_handshake(shared: &Arc<ServerShared>) -> Option<Self> {
        let mut counts = shared.counts.lock().unwrap_or_else(|e| e.into_inner());
        if counts.handshakes >= shared.limits.max_handshakes {
            return None;
        }
        counts.handshakes += 1;
        #[cfg(test)]
        counts.record_peak();
        drop(counts);
        Some(Self {
            shared: Arc::clone(shared),
            stage: PermitStage::Handshake,
        })
    }

    fn promote_to_session(&mut self) -> bool {
        let mut counts = self.shared.counts.lock().unwrap_or_else(|e| e.into_inner());
        if counts.sessions >= self.shared.limits.max_connections {
            return false;
        }
        counts.handshakes -= 1;
        counts.sessions += 1;
        #[cfg(test)]
        counts.record_peak();
        self.stage = PermitStage::Session;
        true
    }
}

impl Drop for ConnectionPermit {
    fn drop(&mut self) {
        let mut counts = self.shared.counts.lock().unwrap_or_else(|e| e.into_inner());
        match self.stage {
            PermitStage::Handshake => counts.handshakes -= 1,
            PermitStage::Session => counts.sessions -= 1,
        }
    }
}

/// Serves each connection `accept` gives until the server stops. A failed
/// accept is tried again after `ACCEPT_RETRY_DELAY`, so a moment without
/// descriptors does not end the server for good.
fn accept_loop(mut accept: impl FnMut() -> io::Result<TcpStream>, shared: Arc<ServerShared>) {
    let mut conns: Vec<JoinHandle<()>> = Vec::new();
    while !shared.stop.load(Ordering::Relaxed) {
        conns.retain(|handle| !handle.is_finished());
        match accept() {
            Ok(stream) => {
                let Some(permit) = ConnectionPermit::try_acquire_handshake(&shared) else {
                    let _ = stream.shutdown(Shutdown::Both);
                    continue;
                };
                // BSD/macOS inherits the non-blocking flag from the listener.
                let _ = stream.set_nonblocking(false);
                let conn_shared = Arc::clone(&shared);
                if let Ok(handle) = std::thread::Builder::new()
                    .name("acacia-inspect-conn".to_owned())
                    .spawn(move || handle_connection(stream, conn_shared, permit))
                {
                    conns.push(handle);
                }
            }
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(ACCEPT_POLL_TICK);
            }
            Err(_) => std::thread::sleep(ACCEPT_RETRY_DELAY),
        }
    }
    for handle in conns {
        let _ = handle.join();
    }
}

fn detect_transport(stream: TcpStream, shared: &ServerShared, deadline: Instant) -> Option<WireStream> {
    let _ = stream.set_read_timeout(Some(IO_POLL_TICK));
    let _ = stream.set_write_timeout(Some(WRITE_TIMEOUT));
    let mut prefix = [0u8; 4];
    while !shared.stop.load(Ordering::Relaxed) {
        match stream.peek(&mut prefix) {
            Ok(0) => return None,
            Ok(n) if n >= 4 => {
                return if &prefix == b"GET " {
                    tungstenite::accept(SingleReadStream::new(stream))
                        .ok()
                        .map(WireStream::from_websocket)
                } else {
                    Some(WireStream::from_tcp(stream))
                };
            }
            Ok(_) => {
                if Instant::now() >= deadline {
                    return None;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(err)
                if matches!(
                    err.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted
                ) =>
            {
                if Instant::now() >= deadline {
                    return None;
                }
            }
            Err(_) => return None,
        }
    }
    None
}

fn handle_connection(stream: TcpStream, shared: Arc<ServerShared>, mut permit: ConnectionPermit) {
    let handshake_deadline = Instant::now() + shared.limits.handshake_timeout;
    let Some(mut wire) = detect_transport(stream, &shared, handshake_deadline) else {
        return;
    };
    if wire.configure_timeouts(IO_POLL_TICK, WRITE_TIMEOUT).is_err() {
        return;
    }
    if !await_handshake(&mut wire, &shared, &mut permit, handshake_deadline) {
        return;
    }
    serve_authenticated(wire, &shared);
}

fn await_handshake(
    wire: &mut WireStream,
    shared: &ServerShared,
    permit: &mut ConnectionPermit,
    deadline: Instant,
) -> bool {
    while !shared.stop.load(Ordering::Relaxed) {
        match wire.poll_recv(MAX_HANDSHAKE_FRAME_BYTES) {
            Ok(Some(WireMessage::ClientHello {
                protocol_version,
                token,
            })) => {
                return verify_hello(wire, shared, protocol_version, &token)
                    && permit.promote_to_session()
                    && send_server_hello(wire, shared);
            }
            Ok(Some(_)) => {
                let _ = wire.send(&WireMessage::AuthRejected {
                    reason: "expected ClientHello".to_owned(),
                });
                return false;
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    return false;
                }
            }
            Err(_) => return false,
        }
    }
    false
}

fn serve_authenticated(mut wire: WireStream, shared: &ServerShared) {
    let mut pending: Vec<(u64, Receiver<QueuedOutcome>)> = Vec::new();
    let mut last_activity = Instant::now();
    while !shared.stop.load(Ordering::Relaxed) {
        if !flush_pending_replies(&mut wire, &mut pending) {
            return;
        }
        match wire.poll_recv(MAX_FRAME_BYTES) {
            Ok(Some(msg)) => {
                last_activity = Instant::now();
                if !handle_authenticated_message(&mut wire, shared, &mut pending, msg) {
                    return;
                }
            }
            Ok(None) => {
                if Instant::now().saturating_duration_since(last_activity) >= shared.limits.idle_timeout {
                    return;
                }
            }
            Err(_) => return,
        }
    }
}

fn flush_pending_replies(wire: &mut WireStream, pending: &mut Vec<(u64, Receiver<QueuedOutcome>)>) -> bool {
    let mut idx = 0;
    while idx < pending.len() {
        match pending[idx].1.try_recv() {
            Ok(outcome) => {
                let (seq, _) = pending.swap_remove(idx);
                if wire
                    .send(&WireMessage::Reply {
                        seq,
                        reply: outcome.reply,
                    })
                    .is_err()
                {
                    return false;
                }
            }
            Err(TryRecvError::Empty) => idx += 1,
            Err(TryRecvError::Disconnected) => {
                let (seq, _) = pending.swap_remove(idx);
                let _ = wire.send(&WireMessage::Reply {
                    seq,
                    reply: Err(InspectionUnavailable::SessionEnded {
                        detail: "remote inspection server stopped".to_owned(),
                    }),
                });
            }
        }
    }
    true
}

fn handle_authenticated_message(
    wire: &mut WireStream,
    shared: &ServerShared,
    pending: &mut Vec<(u64, Receiver<QueuedOutcome>)>,
    msg: WireMessage,
) -> bool {
    match msg {
        WireMessage::ClientHello {
            protocol_version,
            token,
        } => verify_hello(wire, shared, protocol_version, &token) && send_server_hello(wire, shared),
        WireMessage::Ping { seq } => wire.send(&WireMessage::Pong { seq }).is_ok(),
        WireMessage::Capture { seq, request } => enqueue_for_world(wire, shared, pending, seq, false, request),
        WireMessage::Command { seq, request } => enqueue_for_world(wire, shared, pending, seq, true, request),
        _ => true,
    }
}

fn verify_hello(wire: &mut WireStream, shared: &ServerShared, protocol_version: u16, token: &[u8; 32]) -> bool {
    if protocol_version != PROTOCOL_VERSION {
        let _ = wire.send(&WireMessage::AuthRejected {
            reason: format!("unsupported protocol version {protocol_version}"),
        });
        return false;
    }
    if !shared.token.verify(token) {
        let _ = wire.send(&WireMessage::AuthRejected {
            reason: "invalid bearer token".to_owned(),
        });
        return false;
    }
    true
}

fn send_server_hello(wire: &mut WireStream, shared: &ServerShared) -> bool {
    wire.send(&WireMessage::ServerHello {
        protocol_version: PROTOCOL_VERSION,
        session: shared.session,
    })
    .is_ok()
}

fn enqueue_for_world(
    wire: &mut WireStream,
    shared: &ServerShared,
    pending: &mut Vec<(u64, Receiver<QueuedOutcome>)>,
    seq: u64,
    is_command: bool,
    request: InspectionRequest,
) -> bool {
    let (reply_tx, reply_rx) = mpsc::channel();
    let queued = QueuedRequest {
        is_command,
        request,
        reply_tx,
    };
    if shared.enqueue(queued).is_err() {
        return wire
            .send(&WireMessage::Reply {
                seq,
                reply: Err(InspectionUnavailable::ProviderFailed {
                    domain: "acacia.inspection".to_owned(),
                    detail: "remote inspection server queue full".to_owned(),
                }),
            })
            .is_ok();
    }
    pending.push((seq, reply_rx));
    true
}

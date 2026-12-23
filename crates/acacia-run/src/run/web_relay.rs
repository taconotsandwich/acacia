//! Bidirectional TCP/WebSocket inspection relay hosted by `acacia run --target web --inspect`.

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use acacia_inspection::{
    ENDPOINT_LOG_PREFIX, InspectToken, MAX_FRAME_BYTES, MAX_HANDSHAKE_FRAME_BYTES, PROTOCOL_VERSION, RemoteWireError,
    remote::{FrameReader, WireMessage, decode_frame, encode_frame},
};
use acacia_web_bundle_server::{ReplayStream, WebBundleRoutes};
use tungstenite::error::ProtocolError;
use tungstenite::protocol::WebSocketConfig;
use tungstenite::{Message, WebSocket};

use super::browser::launch_query;
use crate::error::RunError;
use crate::run::RunInspectConfig;

/// The path at which the relay takes the WebSocket of the player's page, with
/// the relay's player secret as one more segment.
const PLAYER_PATH: &str = "/__acacia/inspect/player";
const POLL_TICK: Duration = Duration::from_millis(15);
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
pub(super) const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_PENDING_FRAMES: usize = 256;
/// The bytes of all the frames that wait for a player: as many as one frame
/// may hold, so that any frame can wait.
const MAX_PENDING_BYTES: usize = MAX_FRAME_BYTES;
/// The reason a client is refused that sends no whole frame in its handshake.
const HELLO_TIMED_OUT: &str = "no ClientHello before the handshake timed out";
/// How many connections may be in their handshake at once, each on a thread
/// of its own. One more is closed unread.
const MAX_HANDSHAKES: usize = 8;
/// How long the accept loop waits after a failed accept, such as one for
/// which the process has no descriptor left, before it accepts again.
const ACCEPT_RETRY_DELAY: Duration = Duration::from_millis(100);
/// The bytes of the `u32` length that starts each frame, which a WebSocket
/// message carries ahead of the frame.
const FRAME_LENGTH_BYTES: usize = size_of::<u32>();

/// The two ends of the relay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Player,
    Client,
}

/// The connection that gets the frames for one side.
struct Peer {
    id: u64,
    frames: Sender<Vec<u8>>,
}

#[derive(Default)]
struct RelayHub {
    player: Option<Peer>,
    client: Option<Peer>,
    /// The id of the last connection attached to either side.
    last_id: u64,
    pending_to_player: VecDeque<Vec<u8>>,
    /// The bytes of `pending_to_player`.
    pending_bytes: usize,
    /// The `ClientHello` of the attached client, if it was admitted. Each
    /// player that attaches gets it first, since a reloaded page has not seen
    /// it and would refuse the client's frames.
    client_hello: Option<Vec<u8>>,
    /// How many connections are in their handshake.
    handshakes: usize,
}

impl RelayHub {
    fn peer(&mut self, side: Side) -> &mut Option<Peer> {
        match side {
            Side::Player => &mut self.player,
            Side::Client => &mut self.client,
        }
    }

    /// Give the frames for `side` to a new connection, in place of the one
    /// that got them. The result is the id that detaches it.
    fn attach(&mut self, side: Side, frames: Sender<Vec<u8>>) -> u64 {
        if side == Side::Player {
            for frame in self
                .client_hello
                .iter()
                .cloned()
                .chain(self.pending_to_player.drain(..))
            {
                let _ = frames.send(frame);
            }
            self.pending_bytes = 0;
        } else {
            self.client_hello = None;
        }
        self.last_id += 1;
        let id = self.last_id;
        *self.peer(side) = Some(Peer { id, frames });
        id
    }

    /// Attach an admitted client, whose `ClientHello` is `hello`, and give the
    /// hello to the player. The result is the id that detaches it.
    fn admit(&mut self, frames: Sender<Vec<u8>>, hello: Vec<u8>) -> u64 {
        let id = self.attach(Side::Client, frames);
        if let Some(player) = &self.player {
            let _ = player.frames.send(hello.clone());
        }
        self.client_hello = Some(hello);
        id
    }

    /// Detach the connection `id`, unless a newer one has taken its place.
    fn detach(&mut self, side: Side, id: u64) {
        if self.peer(side).take_if(|peer| peer.id == id).is_some() && side == Side::Client {
            self.client_hello = None;
        }
    }

    /// Send `frame` to `side`. One for a player that is not connected waits
    /// for it while `MAX_PENDING_FRAMES` and `MAX_PENDING_BYTES` leave room,
    /// one for a client is dropped.
    fn forward(&mut self, side: Side, frame: Vec<u8>) {
        let undelivered = match self.peer(side) {
            Some(peer) => peer.frames.send(frame).err().map(|error| error.0),
            None => Some(frame),
        };
        if let Some(frame) = undelivered
            && side == Side::Player
            && self.pending_to_player.len() < MAX_PENDING_FRAMES
            && self.pending_bytes + frame.len() <= MAX_PENDING_BYTES
        {
            self.pending_bytes += frame.len();
            self.pending_to_player.push_back(frame);
        }
    }
}

/// A place among the `MAX_HANDSHAKES` connections that may be in their
/// handshake at once, which it gives back when dropped.
struct HandshakeSlot {
    hub: Arc<Mutex<RelayHub>>,
}

impl HandshakeSlot {
    /// `None` while every place is taken.
    fn take(hub: &Arc<Mutex<RelayHub>>) -> Option<Self> {
        let mut locked = lock(hub);
        if locked.handshakes >= MAX_HANDSHAKES {
            return None;
        }
        locked.handshakes += 1;
        Some(Self { hub: Arc::clone(hub) })
    }
}

impl Drop for HandshakeSlot {
    fn drop(&mut self) {
        lock(&self.hub).handshakes -= 1;
    }
}

/// A connection's place in the hub, which it leaves when this is dropped. A
/// newer connection of the same side takes the place, and `frames` ends then.
struct Attachment {
    hub: Arc<Mutex<RelayHub>>,
    side: Side,
    id: u64,
    frames: Receiver<Vec<u8>>,
}

impl Attachment {
    fn new(hub: &Arc<Mutex<RelayHub>>, side: Side) -> Self {
        let (sender, frames) = mpsc::channel();
        let id = lock(hub).attach(side, sender);
        Self {
            hub: Arc::clone(hub),
            side,
            id,
            frames,
        }
    }

    /// The place of a client admitted with `hello`, which every player gets
    /// before the client's frames.
    fn admit(hub: &Arc<Mutex<RelayHub>>, hello: Vec<u8>) -> Self {
        let (sender, frames) = mpsc::channel();
        let id = lock(hub).admit(sender, hello);
        Self {
            hub: Arc::clone(hub),
            side: Side::Client,
            id,
            frames,
        }
    }

    /// Send `frame` to the other side.
    fn forward(&self, frame: Vec<u8>) {
        let other = match self.side {
            Side::Player => Side::Client,
            Side::Client => Side::Player,
        };
        lock(&self.hub).forward(other, frame);
    }
}

impl Drop for Attachment {
    fn drop(&mut self) {
        lock(&self.hub).detach(self.side, self.id);
    }
}

fn lock(hub: &Mutex<RelayHub>) -> MutexGuard<'_, RelayHub> {
    hub.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Hosts an authenticated WebSocket relay between the browser WASM player (`/__acacia/inspect/player/<secret>`)
/// and native `RemoteInspectionClient` callers connecting over TCP or WebSocket.
pub(super) struct WebInspectRelay {
    local_addr: SocketAddr,
    token: InspectToken,
    /// The last segment of the player's path, which only the page's address
    /// holds: whoever took the player's place would read the next
    /// `ClientHello`, and with it the token.
    player_secret: InspectToken,
    hub: Arc<Mutex<RelayHub>>,
    stop: Arc<AtomicBool>,
    workers: Mutex<Vec<JoinHandle<()>>>,
}

impl WebInspectRelay {
    /// Refuses a listen address that is not loopback: the relay serves the
    /// player's inspect protocol, and nothing off this machine is to reach it.
    /// A Web run checks before it builds, so a wrong address fails at once.
    pub(super) fn check_listen_addr(addr: SocketAddr) -> Result<(), RunError> {
        if addr.ip().is_loopback() {
            Ok(())
        } else {
            Err(RunError::WebRelayNotLoopback { addr })
        }
    }

    /// Binds the relay on `config.listen_addr`, once `check_listen_addr`
    /// takes it.
    pub(super) fn bind(config: RunInspectConfig) -> Result<Arc<Self>, RunError> {
        Self::check_listen_addr(config.listen_addr)?;
        let listener = TcpListener::bind(config.listen_addr).map_err(|source| RunError::WebRelayBind {
            addr: config.listen_addr,
            source,
        })?;
        let local_addr = listener.local_addr()?;
        listener.set_nonblocking(true)?;
        let relay = Arc::new(Self {
            local_addr,
            token: config.token,
            player_secret: InspectToken::generate(),
            hub: Arc::default(),
            stop: Arc::new(AtomicBool::new(false)),
            workers: Mutex::new(Vec::new()),
        });
        let accept_relay = Arc::clone(&relay);
        let accept = move || listener.accept().map(|(stream, _)| stream);
        let handle = std::thread::Builder::new()
            .name("acacia-web-inspect-listen".to_owned())
            .spawn(move || accept_client_loop(accept_relay, accept))
            .map_err(|source| RunError::WebRelayThreadSpawn { source })?;
        relay.push_worker(handle);
        Ok(relay)
    }

    #[cfg(test)]
    pub(super) fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    pub(super) fn endpoint_announcement(&self) -> String {
        format!("{ENDPOINT_LOG_PREFIX} {} {}", self.local_addr, self.token.to_hex())
    }

    /// The launch values of the player's page, as the query of its address: the
    /// player's path of this relay on the page's own host, and the token.
    pub(super) fn player_query_suffix(&self) -> String {
        launch_query([
            ("inspect.connect", self.player_path().as_str()),
            ("inspect.token", self.token.to_hex().as_str()),
        ])
    }

    fn player_path(&self) -> String {
        format!("{PLAYER_PATH}/{}", self.player_secret.to_hex())
    }

    /// Whether `path` is the player's. The secret is compared in constant time,
    /// so how long a wrong one takes to refuse tells nothing about it.
    fn is_player_path(&self, path: &str) -> bool {
        path.strip_prefix(PLAYER_PATH)
            .and_then(|rest| rest.strip_prefix('/'))
            .and_then(|secret| InspectToken::from_hex(secret).ok())
            .is_some_and(|secret| secret == self.player_secret)
    }

    fn handle_player_ws(self: &Arc<Self>, stream: ReplayStream) {
        let Ok(socket) = tungstenite::accept_with_config(stream, Some(websocket_config(MAX_FRAME_BYTES))) else {
            return;
        };
        let relay = Arc::clone(self);
        if let Ok(handle) = std::thread::Builder::new()
            .name("acacia-web-inspect-player".to_owned())
            .spawn(move || pump_player_ws(socket, relay))
        {
            self.push_worker(handle);
        }
    }

    fn handle_client_ws(self: &Arc<Self>, stream: ReplayStream) {
        self.serve_client("acacia-web-inspect-client-ws", move |_| {
            let config = websocket_config(MAX_HANDSHAKE_FRAME_BYTES);
            let socket = tungstenite::accept_with_config(stream, Some(config)).ok()?;
            Some(ClientPeer::WebSocket(Box::new(socket)))
        });
    }

    /// Serves a client on a thread of its own, unless `MAX_HANDSHAKES`
    /// connections are in their handshake: then `connect` is dropped, and the
    /// connection with it. `connect` gives the client's transport, or `None`
    /// for a connection to drop.
    fn serve_client(
        self: &Arc<Self>,
        thread_name: &str,
        connect: impl FnOnce(&AtomicBool) -> Option<ClientPeer> + Send + 'static,
    ) {
        let Some(slot) = HandshakeSlot::take(&self.hub) else {
            return;
        };
        let relay = Arc::clone(self);
        let serve = move || {
            if let Some(peer) = connect(&relay.stop) {
                relay_client(peer, &relay, slot);
            }
        };
        if let Ok(handle) = std::thread::Builder::new().name(thread_name.to_owned()).spawn(serve) {
            self.push_worker(handle);
        }
    }

    pub(super) fn shutdown(&self) {
        if self.stop.swap(true, Ordering::Relaxed) {
            return;
        }
        let handles: Vec<_> = self
            .workers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
            .collect();
        for handle in handles {
            let _ = handle.join();
        }
    }

    pub(super) fn push_worker(&self, handle: JoinHandle<()>) {
        let mut workers = self.workers.lock().unwrap_or_else(|e| e.into_inner());
        workers.retain(|h| !h.is_finished());
        workers.push(handle);
    }

    #[cfg(test)]
    pub(super) fn worker_count(&self) -> usize {
        self.workers.lock().unwrap_or_else(|e| e.into_inner()).len()
    }
}

impl WebBundleRoutes for WebInspectRelay {
    fn upgrade(self: Arc<Self>, path: &str, stream: ReplayStream) -> Result<(), ReplayStream> {
        match path {
            "/__acacia/inspect/client" => self.handle_client_ws(stream),
            path if self.is_player_path(path) => self.handle_player_ws(stream),
            _ => return Err(stream),
        }
        Ok(())
    }
}

/// Serves each connection that `accept` gives until the relay stops. A failed
/// accept is logged and tried again after `ACCEPT_RETRY_DELAY`, so that a
/// moment without descriptors does not end the relay for good.
fn accept_client_loop(relay: Arc<WebInspectRelay>, mut accept: impl FnMut() -> io::Result<TcpStream>) {
    while !relay.stop.load(Ordering::Relaxed) {
        match accept() {
            Ok(stream) => {
                let _ = stream.set_nonblocking(false);
                let deadline = Instant::now() + HANDSHAKE_TIMEOUT;
                relay.serve_client("acacia-web-inspect-client", move |stop| {
                    detect_client_peer(stream, stop, deadline)
                });
            }
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(POLL_TICK);
            }
            Err(error) => {
                eprintln!("Web inspect relay could not accept a connection: {error}");
                std::thread::sleep(ACCEPT_RETRY_DELAY);
            }
        }
    }
}

pub(super) enum ClientPeer {
    Tcp {
        stream: TcpStream,
        reader: FrameReader,
        scratch: Vec<u8>,
    },
    WebSocket(Box<WebSocket<ReplayStream>>),
}

impl ClientPeer {
    fn tcp_stream(&self) -> &TcpStream {
        match self {
            Self::Tcp { stream, .. } => stream,
            Self::WebSocket(socket) => socket.get_ref().get_ref(),
        }
    }
}

/// What the first frame of a client decided.
enum Admission {
    /// A `ClientHello` that shows the token, as the frame to give the player.
    Admitted(Vec<u8>),
    /// Any other first frame, or none by the deadline, with the reason the
    /// client is told.
    Refused(String),
    /// The connection or the relay ended first.
    Ended,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DetectedPrefix {
    WebSocket,
    Tcp,
}

pub(super) fn detect_client_prefix(
    stop: &AtomicBool,
    deadline: Instant,
    mut peek: impl FnMut(&mut [u8]) -> io::Result<usize>,
) -> Option<DetectedPrefix> {
    let mut prefix = [0u8; 4];
    while !stop.load(Ordering::Relaxed) {
        match peek(&mut prefix) {
            Ok(0) => return None,
            Ok(n) if n >= 4 => {
                return Some(if &prefix == b"GET " {
                    DetectedPrefix::WebSocket
                } else {
                    DetectedPrefix::Tcp
                });
            }
            Ok(_) => {
                if Instant::now() >= deadline {
                    return Some(DetectedPrefix::Tcp);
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

pub(super) fn detect_client_peer(stream: TcpStream, stop: &AtomicBool, deadline: Instant) -> Option<ClientPeer> {
    let _ = stream.set_read_timeout(Some(POLL_TICK));
    let _ = stream.set_write_timeout(Some(WRITE_TIMEOUT));
    match detect_client_prefix(stop, deadline, |buf| stream.peek(buf))? {
        DetectedPrefix::WebSocket => {
            let config = websocket_config(MAX_HANDSHAKE_FRAME_BYTES);
            let socket = tungstenite::accept_with_config(ReplayStream::new(Vec::new(), stream), Some(config)).ok()?;
            Some(ClientPeer::WebSocket(Box::new(socket)))
        }
        DetectedPrefix::Tcp => Some(ClientPeer::Tcp {
            stream,
            reader: FrameReader::new(),
            scratch: vec![0u8; 8192],
        }),
    }
}

/// Attaches a client whose first frame shows the token, then relays its
/// frames until it, a newer client or the relay ends. Any other client is told
/// why with `AuthRejected` and closed: the player has one socket for every
/// client, so no frame of a client that has not shown the token may reach it.
/// The client holds `slot` while the relay reads its first frame, and may send
/// frames above `MAX_HANDSHAKE_FRAME_BYTES` only once admitted.
fn relay_client(mut peer: ClientPeer, relay: &WebInspectRelay, slot: HandshakeSlot) {
    let stream = peer.tcp_stream();
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(POLL_TICK));
    let _ = stream.set_write_timeout(Some(WRITE_TIMEOUT));

    let admission = read_hello(&mut peer, &relay.token, &relay.stop);
    drop(slot);
    let hello = match admission {
        Admission::Admitted(hello) => hello,
        Admission::Refused(reason) => {
            if let Ok(frame) = encode_frame(&WireMessage::AuthRejected { reason }) {
                let _ = send_client_frame(&mut peer, &frame);
            }
            return;
        }
        Admission::Ended => return,
    };
    if let ClientPeer::WebSocket(socket) = &mut peer {
        socket.set_config(|config| *config = websocket_config(MAX_FRAME_BYTES));
    }
    let attachment = Attachment::admit(&relay.hub, hello);
    while !relay.stop.load(Ordering::Relaxed) {
        loop {
            match attachment.frames.try_recv() {
                Ok(frame) => {
                    if send_client_frame(&mut peer, &frame).is_err() {
                        return;
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }
        match reencode(poll_client_message(&mut peer, MAX_FRAME_BYTES)) {
            Ok(Some(frame)) => attachment.forward(frame),
            Ok(None) => {}
            Err(_) => return,
        }
    }
}

/// Reads the first frame of a client, of at most `MAX_HANDSHAKE_FRAME_BYTES`,
/// within `HANDSHAKE_TIMEOUT`. Only a `ClientHello` of `PROTOCOL_VERSION` that
/// shows `token` admits the client.
fn read_hello(peer: &mut ClientPeer, token: &InspectToken, stop: &AtomicBool) -> Admission {
    let deadline = Instant::now() + HANDSHAKE_TIMEOUT;
    while !stop.load(Ordering::Relaxed) {
        let message = match poll_client_message(peer, MAX_HANDSHAKE_FRAME_BYTES) {
            Ok(Some(message)) => message,
            Ok(None) if Instant::now() < deadline => continue,
            Ok(None) => return Admission::Refused(HELLO_TIMED_OUT.to_owned()),
            Err(RemoteWireError::IO(_)) => return Admission::Ended,
            Err(error) => return Admission::Refused(error.to_string()),
        };
        return match message {
            WireMessage::ClientHello { protocol_version, .. } if protocol_version != PROTOCOL_VERSION => {
                Admission::Refused(format!("unsupported protocol version {protocol_version}"))
            }
            WireMessage::ClientHello { token: candidate, .. } if !token.verify(&candidate) => {
                Admission::Refused("invalid bearer token".to_owned())
            }
            hello @ WireMessage::ClientHello { .. } => match encode_frame(&hello) {
                Ok(frame) => Admission::Admitted(frame),
                Err(error) => Admission::Refused(error.to_string()),
            },
            _ => Admission::Refused("expected ClientHello".to_owned()),
        };
    }
    Admission::Ended
}

fn send_client_frame(peer: &mut ClientPeer, frame: &[u8]) -> Result<(), RemoteWireError> {
    match peer {
        ClientPeer::Tcp { stream, .. } => {
            stream.write_all(frame)?;
            stream.flush()?;
            Ok(())
        }
        ClientPeer::WebSocket(socket) => socket
            .send(Message::Binary(frame.to_vec().into()))
            .map_err(|err| RemoteWireError::Codec(err.to_string())),
    }
}

/// Reads a message of at most `max_len` bytes from `peer` once it is whole, or
/// `None` before then. A call reads once at most, so that the caller sees its
/// deadline and the stop flag however slowly the bytes come.
fn poll_client_message(peer: &mut ClientPeer, max_len: usize) -> Result<Option<WireMessage>, RemoteWireError> {
    match peer {
        ClientPeer::Tcp {
            stream,
            reader,
            scratch,
        } => {
            if let Some(message) = reader.next_frame(max_len)? {
                return Ok(Some(message));
            }
            match stream.read(scratch) {
                Ok(0) => Err(RemoteWireError::IO(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "client closed connection",
                ))),
                Ok(n) => {
                    reader.push_bytes(&scratch[..n]);
                    reader.next_frame(max_len)
                }
                Err(err)
                    if matches!(
                        err.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted
                    ) =>
                {
                    Ok(None)
                }
                Err(err) => Err(RemoteWireError::IO(err)),
            }
        }
        ClientPeer::WebSocket(socket) => poll_ws_message(socket.as_mut(), max_len),
    }
}

/// The frame to forward for a polled message.
fn reencode(polled: Result<Option<WireMessage>, RemoteWireError>) -> Result<Option<Vec<u8>>, RemoteWireError> {
    polled?.as_ref().map(encode_frame).transpose()
}

fn pump_player_ws(mut socket: WebSocket<ReplayStream>, relay: Arc<WebInspectRelay>) {
    let _ = socket.get_ref().get_ref().set_nonblocking(false);
    let _ = socket.get_ref().get_ref().set_read_timeout(Some(POLL_TICK));
    let _ = socket.get_ref().get_ref().set_write_timeout(Some(WRITE_TIMEOUT));

    let attachment = Attachment::new(&relay.hub, Side::Player);
    while !relay.stop.load(Ordering::Relaxed) {
        loop {
            match attachment.frames.try_recv() {
                Ok(frame) => {
                    if socket.send(Message::Binary(frame.into())).is_err() {
                        return;
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }
        match reencode(poll_ws_message(&mut socket, MAX_FRAME_BYTES)) {
            Ok(Some(frame)) => attachment.forward(frame),
            Ok(None) => {}
            Err(_) => return,
        }
    }
}

/// The limits of a WebSocket that carries frames of at most `max_len` bytes,
/// so that tungstenite refuses a longer message from its header and never
/// buffers it.
fn websocket_config(max_len: usize) -> WebSocketConfig {
    let max_message = FRAME_LENGTH_BYTES + max_len;
    WebSocketConfig::default()
        .max_message_size(Some(max_message))
        .max_frame_size(Some(max_message))
}

/// Reads one message from `socket`: a frame of at most `max_len` bytes, or
/// `None` for a control message or for nothing in time. A connection that
/// breaks or ends is an `IO` error.
fn poll_ws_message<S: Read + Write>(
    socket: &mut WebSocket<S>,
    max_len: usize,
) -> Result<Option<WireMessage>, RemoteWireError> {
    match socket.read() {
        Ok(Message::Binary(bytes)) => decode_frame(&bytes, max_len).map(Some),
        Ok(Message::Ping(payload)) => socket
            .send(Message::Pong(payload))
            .map(|()| None)
            .map_err(|err| RemoteWireError::Codec(err.to_string())),
        Ok(Message::Pong(_) | Message::Frame(_)) => Ok(None),
        Ok(Message::Close(_)) => Err(RemoteWireError::IO(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "websocket peer closed",
        ))),
        Ok(Message::Text(_)) => Err(RemoteWireError::Codec(
            "unexpected text frame on inspection relay".to_owned(),
        )),
        Err(tungstenite::Error::Io(err))
            if matches!(
                err.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted
            ) =>
        {
            Ok(None)
        }
        Err(tungstenite::Error::Io(err)) => Err(RemoteWireError::IO(err)),
        Err(
            tungstenite::Error::ConnectionClosed
            | tungstenite::Error::AlreadyClosed
            | tungstenite::Error::Protocol(ProtocolError::ResetWithoutClosingHandshake),
        ) => Err(RemoteWireError::IO(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "websocket closed",
        ))),
        Err(err) => Err(RemoteWireError::Codec(err.to_string())),
    }
}

#[cfg(test)]
#[path = "../tests/run/web_relay.rs"]
mod tests;

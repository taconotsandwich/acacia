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
    ENDPOINT_LOG_PREFIX, InspectToken, MAX_FRAME_BYTES, RemoteWireError,
    remote::{FrameReader, WireMessage, decode_frame, encode_frame},
};
use acacia_web_bundle_server::{ReplayStream, WebBundleRoutes};
use tungstenite::{Message, WebSocket};

use super::browser::launch_query;
use crate::error::RunError;
use crate::run::RunInspectConfig;

/// The path at which the relay takes the WebSocket of the player's page.
const PLAYER_PATH: &str = "/__acacia/inspect/player";
const POLL_TICK: Duration = Duration::from_millis(15);
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
pub(super) const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_PENDING_FRAMES: usize = 256;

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
            for frame in self.pending_to_player.drain(..) {
                let _ = frames.send(frame);
            }
        }
        self.last_id += 1;
        let id = self.last_id;
        *self.peer(side) = Some(Peer { id, frames });
        id
    }

    /// Detach the connection `id`, unless a newer one has taken its place.
    fn detach(&mut self, side: Side, id: u64) {
        self.peer(side).take_if(|peer| peer.id == id);
    }

    /// Send `frame` to `side`. One for a player that is not connected waits
    /// for it, one for a client is dropped.
    fn forward(&mut self, side: Side, frame: Vec<u8>) {
        let undelivered = match self.peer(side) {
            Some(peer) => peer.frames.send(frame).err().map(|error| error.0),
            None => Some(frame),
        };
        if let Some(frame) = undelivered
            && side == Side::Player
            && self.pending_to_player.len() < MAX_PENDING_FRAMES
        {
            self.pending_to_player.push_back(frame);
        }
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

/// Hosts an authenticated WebSocket relay between the browser WASM player (`/__acacia/inspect/player`)
/// and native `RemoteInspectionClient` callers connecting over TCP or WebSocket.
pub(super) struct WebInspectRelay {
    local_addr: SocketAddr,
    token: InspectToken,
    hub: Arc<Mutex<RelayHub>>,
    stop: Arc<AtomicBool>,
    workers: Mutex<Vec<JoinHandle<()>>>,
}

impl WebInspectRelay {
    pub(super) fn bind(config: RunInspectConfig) -> Result<Arc<Self>, RunError> {
        let listener = TcpListener::bind(config.listen_addr).map_err(|source| RunError::WebRelayBind {
            addr: config.listen_addr,
            source,
        })?;
        let local_addr = listener.local_addr()?;
        listener.set_nonblocking(true)?;
        let relay = Arc::new(Self {
            local_addr,
            token: config.token,
            hub: Arc::default(),
            stop: Arc::new(AtomicBool::new(false)),
            workers: Mutex::new(Vec::new()),
        });
        let accept_relay = Arc::clone(&relay);
        let handle = std::thread::Builder::new()
            .name("acacia-web-inspect-listen".to_owned())
            .spawn(move || accept_client_loop(listener, accept_relay))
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
    /// path of this relay on the page's own host, and the token.
    pub(super) fn player_query_suffix(&self) -> String {
        launch_query([
            ("inspect.connect", PLAYER_PATH),
            ("inspect.token", self.token.to_hex().as_str()),
        ])
    }

    fn handle_player_ws(self: &Arc<Self>, stream: ReplayStream) {
        let Ok(socket) = tungstenite::accept(stream) else {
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
        let Ok(socket) = tungstenite::accept(stream) else {
            return;
        };
        let relay = Arc::clone(self);
        if let Ok(handle) = std::thread::Builder::new()
            .name("acacia-web-inspect-client-ws".to_owned())
            .spawn(move || pump_client_peer(ClientPeer::WebSocket(Box::new(socket)), relay))
        {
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
            PLAYER_PATH => self.handle_player_ws(stream),
            "/__acacia/inspect/client" => self.handle_client_ws(stream),
            _ => return Err(stream),
        }
        Ok(())
    }
}

fn accept_client_loop(listener: TcpListener, relay: Arc<WebInspectRelay>) {
    while !relay.stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, _)) => {
                let _ = stream.set_nonblocking(false);
                let conn_relay = Arc::clone(&relay);
                if let Ok(handle) = std::thread::Builder::new()
                    .name("acacia-web-inspect-client".to_owned())
                    .spawn(move || {
                        if let Some(peer) =
                            detect_client_peer(stream, &conn_relay.stop, Instant::now() + HANDSHAKE_TIMEOUT)
                        {
                            pump_client_peer(peer, conn_relay);
                        }
                    })
                {
                    relay.push_worker(handle);
                }
            }
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(POLL_TICK);
            }
            Err(_) => break,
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
            let socket = tungstenite::accept(ReplayStream::new(Vec::new(), stream)).ok()?;
            Some(ClientPeer::WebSocket(Box::new(socket)))
        }
        DetectedPrefix::Tcp => Some(ClientPeer::Tcp {
            stream,
            reader: FrameReader::new(),
            scratch: vec![0u8; 8192],
        }),
    }
}

fn pump_client_peer(mut peer: ClientPeer, relay: Arc<WebInspectRelay>) {
    let tcp_ref = match &peer {
        ClientPeer::Tcp { stream, .. } => stream,
        ClientPeer::WebSocket(sock) => sock.get_ref().get_ref(),
    };
    let _ = tcp_ref.set_nonblocking(false);
    let _ = tcp_ref.set_read_timeout(Some(POLL_TICK));
    let _ = tcp_ref.set_write_timeout(Some(WRITE_TIMEOUT));

    let attachment = Attachment::new(&relay.hub, Side::Client);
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
        match poll_client_frame(&mut peer) {
            Ok(Some(frame)) => attachment.forward(frame),
            Ok(None) => {}
            Err(_) => return,
        }
    }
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

fn poll_client_frame(peer: &mut ClientPeer) -> Result<Option<Vec<u8>>, RemoteWireError> {
    match peer {
        ClientPeer::Tcp {
            stream,
            reader,
            scratch,
        } => {
            if let Some(msg) = reader.next_frame(MAX_FRAME_BYTES)? {
                return encode_frame(&msg).map(Some);
            }
            loop {
                match stream.read(scratch) {
                    Ok(0) => {
                        return Err(RemoteWireError::IO(io::Error::new(
                            io::ErrorKind::UnexpectedEof,
                            "client closed connection",
                        )));
                    }
                    Ok(n) => {
                        reader.push_bytes(&scratch[..n]);
                        if let Some(msg) = reader.next_frame(MAX_FRAME_BYTES)? {
                            return encode_frame(&msg).map(Some);
                        }
                    }
                    Err(err)
                        if matches!(
                            err.kind(),
                            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted
                        ) =>
                    {
                        return Ok(None);
                    }
                    Err(err) => return Err(RemoteWireError::IO(err)),
                }
            }
        }
        ClientPeer::WebSocket(socket) => poll_ws_frame(socket.as_mut()),
    }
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
        match poll_ws_frame(&mut socket) {
            Ok(Some(frame)) => attachment.forward(frame),
            Ok(None) => {}
            Err(_) => return,
        }
    }
}

fn poll_ws_frame<S: Read + Write>(socket: &mut WebSocket<S>) -> Result<Option<Vec<u8>>, RemoteWireError> {
    loop {
        match socket.read() {
            Ok(Message::Binary(bytes)) => {
                let msg: WireMessage = decode_frame(&bytes, MAX_FRAME_BYTES)?;
                return encode_frame(&msg).map(Some);
            }
            Ok(Message::Ping(payload)) => {
                socket
                    .send(Message::Pong(payload))
                    .map_err(|err| RemoteWireError::Codec(err.to_string()))?;
            }
            Ok(Message::Pong(_)) | Ok(Message::Frame(_)) => {}
            Ok(Message::Close(_)) => {
                return Err(RemoteWireError::IO(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "websocket peer closed",
                )));
            }
            Ok(Message::Text(_)) => {
                return Err(RemoteWireError::Codec(
                    "unexpected text frame on inspection relay".to_owned(),
                ));
            }
            Err(tungstenite::Error::Io(err))
                if matches!(
                    err.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted
                ) =>
            {
                return Ok(None);
            }
            Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => {
                return Err(RemoteWireError::IO(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "websocket closed",
                )));
            }
            Err(err) => return Err(RemoteWireError::Codec(err.to_string())),
        }
    }
}

#[cfg(test)]
#[path = "../tests/run/web_relay.rs"]
mod tests;

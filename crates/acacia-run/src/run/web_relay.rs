//! Bidirectional TCP/WebSocket inspection relay hosted by `acacia run --target web --inspect`.

use std::collections::VecDeque;
use std::io::{self, Cursor, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use acacia_inspection::{
    ENDPOINT_LOG_PREFIX, InspectToken, MAX_FRAME_BYTES, RemoteWireError,
    remote::{FrameReader, WireMessage, decode_frame, encode_frame},
};
use tungstenite::{Message, WebSocket};

use crate::error::RunError;
use crate::run::RunInspectConfig;

const POLL_TICK: Duration = Duration::from_millis(15);
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
pub(super) const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_PENDING_FRAMES: usize = 256;

/// `TcpStream` wrapped with already-read HTTP upgrade bytes so `tungstenite::accept`
/// consumes the exact stream without losing pipelined bytes.
pub(super) struct PrefixedStream {
    head: Cursor<Vec<u8>>,
    inner: TcpStream,
}

impl PrefixedStream {
    pub(super) fn new(head: Vec<u8>, inner: TcpStream) -> Self {
        Self {
            head: Cursor::new(head),
            inner,
        }
    }
}

impl Read for PrefixedStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let pos = self.head.position() as usize;
        if pos < self.head.get_ref().len() {
            return self.head.read(buf);
        }
        self.inner.read(buf)
    }
}

impl Write for PrefixedStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.inner.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

struct RelayHub {
    player_tx: Option<Sender<Vec<u8>>>,
    client_tx: Option<Sender<Vec<u8>>>,
    pending_to_player: VecDeque<Vec<u8>>,
}

impl RelayHub {
    fn new() -> Self {
        Self {
            player_tx: None,
            client_tx: None,
            pending_to_player: VecDeque::new(),
        }
    }

    fn attach_player(&mut self, tx: Sender<Vec<u8>>) {
        while let Some(frame) = self.pending_to_player.pop_front() {
            if tx.send(frame).is_err() {
                return;
            }
        }
        self.player_tx = Some(tx);
    }

    fn detach_player(&mut self) {
        self.player_tx = None;
    }

    fn attach_client(&mut self, tx: Sender<Vec<u8>>) {
        self.client_tx = Some(tx);
    }

    fn detach_client(&mut self) {
        self.client_tx = None;
    }

    fn forward_to_player(&mut self, frame: Vec<u8>) {
        if let Some(tx) = &self.player_tx {
            if tx.send(frame.clone()).is_ok() {
                return;
            }
            self.player_tx = None;
        }
        if self.pending_to_player.len() < MAX_PENDING_FRAMES {
            self.pending_to_player.push_back(frame);
        }
    }

    fn forward_to_client(&mut self, frame: Vec<u8>) {
        if let Some(tx) = &self.client_tx
            && tx.send(frame).is_err()
        {
            self.client_tx = None;
        }
    }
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
        let listener = TcpListener::bind(config.listen_addr).map_err(|err| {
            RunError::Other(format!(
                "failed to bind Web inspect relay on {}: {err}",
                config.listen_addr
            ))
        })?;
        let local_addr = listener.local_addr()?;
        listener.set_nonblocking(true)?;
        let relay = Arc::new(Self {
            local_addr,
            token: config.token,
            hub: Arc::new(Mutex::new(RelayHub::new())),
            stop: Arc::new(AtomicBool::new(false)),
            workers: Mutex::new(Vec::new()),
        });
        let accept_relay = Arc::clone(&relay);
        let handle = std::thread::Builder::new()
            .name("acacia-web-inspect-listen".to_owned())
            .spawn(move || accept_client_loop(listener, accept_relay))
            .map_err(|err| RunError::Other(format!("failed to spawn inspect relay thread: {err}")))?;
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

    pub(super) fn player_query_suffix(&self) -> String {
        format!(
            "?inspect_ws=%2F__acacia%2Finspect%2Fplayer&inspect_token={}",
            self.token.to_hex()
        )
    }

    pub(super) fn handle_player_ws(self: &Arc<Self>, stream: PrefixedStream) {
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

    pub(super) fn handle_client_ws(self: &Arc<Self>, stream: PrefixedStream) {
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
    WebSocket(Box<WebSocket<PrefixedStream>>),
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
            let socket = tungstenite::accept(PrefixedStream::new(Vec::new(), stream)).ok()?;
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
        ClientPeer::WebSocket(sock) => &sock.get_ref().inner,
    };
    let _ = tcp_ref.set_nonblocking(false);
    let _ = tcp_ref.set_read_timeout(Some(POLL_TICK));
    let _ = tcp_ref.set_write_timeout(Some(WRITE_TIMEOUT));

    let (tx, rx): (Sender<Vec<u8>>, Receiver<Vec<u8>>) = mpsc::channel();
    relay.hub.lock().unwrap_or_else(|e| e.into_inner()).attach_client(tx);

    while !relay.stop.load(Ordering::Relaxed) {
        loop {
            match rx.try_recv() {
                Ok(frame) => {
                    if send_client_frame(&mut peer, &frame).is_err() {
                        relay.hub.lock().unwrap_or_else(|e| e.into_inner()).detach_client();
                        return;
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    relay.hub.lock().unwrap_or_else(|e| e.into_inner()).detach_client();
                    return;
                }
            }
        }
        match poll_client_frame(&mut peer) {
            Ok(Some(frame)) => {
                relay
                    .hub
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .forward_to_player(frame);
            }
            Ok(None) => {}
            Err(_) => break,
        }
    }
    relay.hub.lock().unwrap_or_else(|e| e.into_inner()).detach_client();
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
                        return Err(RemoteWireError::Io(io::Error::new(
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
                    Err(err) => return Err(RemoteWireError::Io(err)),
                }
            }
        }
        ClientPeer::WebSocket(socket) => poll_ws_frame(socket.as_mut()),
    }
}

fn pump_player_ws(mut socket: WebSocket<PrefixedStream>, relay: Arc<WebInspectRelay>) {
    let _ = socket.get_ref().inner.set_nonblocking(false);
    let _ = socket.get_ref().inner.set_read_timeout(Some(POLL_TICK));
    let _ = socket.get_ref().inner.set_write_timeout(Some(WRITE_TIMEOUT));

    let (tx, rx): (Sender<Vec<u8>>, Receiver<Vec<u8>>) = mpsc::channel();
    relay.hub.lock().unwrap_or_else(|e| e.into_inner()).attach_player(tx);

    while !relay.stop.load(Ordering::Relaxed) {
        loop {
            match rx.try_recv() {
                Ok(frame) => {
                    if socket.send(Message::Binary(frame.into())).is_err() {
                        relay.hub.lock().unwrap_or_else(|e| e.into_inner()).detach_player();
                        return;
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    relay.hub.lock().unwrap_or_else(|e| e.into_inner()).detach_player();
                    return;
                }
            }
        }
        match poll_ws_frame(&mut socket) {
            Ok(Some(frame)) => {
                relay
                    .hub
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .forward_to_client(frame);
            }
            Ok(None) => {}
            Err(_) => break,
        }
    }
    relay.hub.lock().unwrap_or_else(|e| e.into_inner()).detach_player();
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
                return Err(RemoteWireError::Io(io::Error::new(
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
                return Err(RemoteWireError::Io(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "websocket closed",
                )));
            }
            Err(err) => return Err(RemoteWireError::Codec(err.to_string())),
        }
    }
}

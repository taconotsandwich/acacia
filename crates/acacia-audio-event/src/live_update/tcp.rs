use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::{AudioLiveContext, AudioLiveSession, MAX_AUDIO_LIVE_REQUEST_BYTES, invalid};
use acacia_audio_core::AudioError;

#[derive(Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AudioLiveUpdateOptions {
    pub address: SocketAddr,
    pub token: String,
    pub max_clients: usize,
    pub max_requests_per_poll: usize,
    pub max_io_bytes_per_poll: usize,
    pub idle_timeout_ms: u64,
}

impl Default for AudioLiveUpdateOptions {
    fn default() -> Self {
        Self {
            address: SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
            token: acacia_core::AssetId::new().to_string(),
            max_clients: 4,
            max_requests_per_poll: 8,
            max_io_bytes_per_poll: 256 * 1024,
            idle_timeout_ms: 15_000,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioLiveUpdateStatus {
    pub address: SocketAddr,
    pub clients: usize,
    pub requests: u64,
    pub bytes_read: u64,
    pub bytes_written: u64,
    pub rejected_frames: u64,
}

/// Opt-in nonblocking TCP transport. Frames are a little-endian u32 byte length
/// followed by one UTF-8 JSON request/response. Poll on the control thread;
/// dropping the server closes its listener and all connected clients.
pub struct AudioLiveUpdate {
    listener: TcpListener,
    session: AudioLiveSession,
    options: AudioLiveUpdateOptions,
    clients: Vec<Client>,
    next_client: usize,
    status: AudioLiveUpdateStatus,
}

impl AudioLiveUpdate {
    pub fn bind(options: AudioLiveUpdateOptions) -> Result<Self, AudioError> {
        if !(1..=16).contains(&options.max_clients)
            || !(1..=64).contains(&options.max_requests_per_poll)
            || !(1024..=4 * 1024 * 1024).contains(&options.max_io_bytes_per_poll)
            || !(1..=120_000).contains(&options.idle_timeout_ms)
        {
            return Err(invalid(
                "invalid live-update connection, polling or timeout limit",
            ));
        }
        let session = AudioLiveSession::new(options.token.clone())?;
        let listener = TcpListener::bind(options.address)?;
        listener.set_nonblocking(true)?;
        let address = listener.local_addr()?;
        Ok(Self {
            listener,
            session,
            options,
            clients: Vec::new(),
            next_client: 0,
            status: AudioLiveUpdateStatus {
                address,
                clients: 0,
                requests: 0,
                bytes_read: 0,
                bytes_written: 0,
                rejected_frames: 0,
            },
        })
    }

    pub fn status(&self) -> AudioLiveUpdateStatus {
        let mut status = self.status.clone();
        status.clients = self.clients.len();
        status
    }

    /// Bounded socket work and at most max_requests_per_poll command dispatches.
    /// An accepted response means the existing control API accepted the edit;
    /// it does not mean the render thread has applied it yet.
    pub fn poll(
        &mut self,
        context: &mut AudioLiveContext<'_>,
    ) -> Result<AudioLiveUpdateStatus, AudioError> {
        for _ in 0..self.options.max_clients {
            match self.listener.accept() {
                Ok((stream, _)) => {
                    if self.clients.len() < self.options.max_clients {
                        stream.set_nonblocking(true)?;
                        stream.set_nodelay(true)?;
                        self.clients.push(Client::new(stream));
                    } else {
                        self.status.rejected_frames = self.status.rejected_frames.saturating_add(1);
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error.into()),
            }
        }
        let mut budget = self.options.max_io_bytes_per_poll;
        let mut requests = 0;
        let count = self.clients.len();
        let start = self.next_client % count.max(1);
        for offset in 0..count {
            let index = (start + offset) % count;
            let client = &mut self.clients[index];
            if client.last_progress.elapsed() >= Duration::from_millis(self.options.idle_timeout_ms)
            {
                client.closed = true;
                continue;
            }
            let before = budget;
            if client.write(&mut budget).is_err() {
                client.closed = true;
            }
            self.status.bytes_written = self
                .status
                .bytes_written
                .saturating_add((before - budget) as u64);
            if client.closed
                || client.response.is_some()
                || requests >= self.options.max_requests_per_poll
                || budget == 0
            {
                continue;
            }
            let before = budget;
            let input = client.read(&mut budget);
            self.status.bytes_read = self
                .status
                .bytes_read
                .saturating_add((before - budget) as u64);
            match input {
                Ok(Some(bytes)) => {
                    requests += 1;
                    self.status.requests = self.status.requests.saturating_add(1);
                    match self.session.process(&bytes, context) {
                        Ok(response) => client.response = Some(Response::new(response)),
                        Err(_) => {
                            client.closed = true;
                            self.status.rejected_frames =
                                self.status.rejected_frames.saturating_add(1);
                        }
                    }
                }
                Ok(None) => {}
                Err(error) => {
                    client.closed = true;
                    if error.kind() == io::ErrorKind::InvalidData {
                        self.status.rejected_frames = self.status.rejected_frames.saturating_add(1);
                    }
                }
            }
        }
        self.clients.retain(|client| !client.closed);
        self.next_client = (start + 1) % self.clients.len().max(1);
        Ok(self.status())
    }
}

struct Client {
    stream: TcpStream,
    header: [u8; 4],
    header_read: usize,
    payload: Vec<u8>,
    payload_read: usize,
    response: Option<Response>,
    closed: bool,
    last_progress: Instant,
}

struct Response {
    header: [u8; 4],
    header_written: usize,
    payload: Vec<u8>,
    payload_written: usize,
}

impl Response {
    fn new(payload: Vec<u8>) -> Self {
        Self {
            header: (payload.len() as u32).to_le_bytes(),
            header_written: 0,
            payload,
            payload_written: 0,
        }
    }
}

impl Client {
    fn new(stream: TcpStream) -> Self {
        Self {
            stream,
            header: [0; 4],
            header_read: 0,
            payload: Vec::new(),
            payload_read: 0,
            response: None,
            closed: false,
            last_progress: Instant::now(),
        }
    }

    fn read(&mut self, budget: &mut usize) -> io::Result<Option<Vec<u8>>> {
        while *budget > 0 {
            let buffer = if self.header_read < 4 {
                &mut self.header[self.header_read..]
            } else {
                if self.payload.is_empty() {
                    let length = u32::from_le_bytes(self.header) as usize;
                    if length == 0 || length > MAX_AUDIO_LIVE_REQUEST_BYTES {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "invalid live-update frame length",
                        ));
                    }
                    self.payload.resize(length, 0);
                }
                &mut self.payload[self.payload_read..]
            };
            let length = buffer.len().min(*budget);
            match self.stream.read(&mut buffer[..length]) {
                Ok(0) => return Err(io::Error::from(io::ErrorKind::UnexpectedEof)),
                Ok(read) => {
                    *budget -= read;
                    self.last_progress = Instant::now();
                    if self.header_read < 4 {
                        self.header_read += read;
                    } else {
                        self.payload_read += read;
                        if self.payload_read == self.payload.len() {
                            self.header_read = 0;
                            self.payload_read = 0;
                            return Ok(Some(std::mem::take(&mut self.payload)));
                        }
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(None),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => return Ok(None),
                Err(error) => return Err(error),
            }
        }
        Ok(None)
    }

    fn write(&mut self, budget: &mut usize) -> io::Result<()> {
        let Some(response) = self.response.as_mut() else {
            return Ok(());
        };
        while *budget > 0 {
            let buffer = if response.header_written < 4 {
                &response.header[response.header_written..]
            } else {
                &response.payload[response.payload_written..]
            };
            let length = buffer.len().min(*budget);
            match self.stream.write(&buffer[..length]) {
                Ok(0) => return Err(io::Error::from(io::ErrorKind::WriteZero)),
                Ok(written) => {
                    *budget -= written;
                    self.last_progress = Instant::now();
                    if response.header_written < 4 {
                        response.header_written += written;
                    } else {
                        response.payload_written += written;
                        if response.payload_written == response.payload.len() {
                            self.response = None;
                            return Ok(());
                        }
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(()),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => return Ok(()),
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }
}

//! Shared blocking/timed-out TCP and WebSocket frame I/O used by client and server.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use tungstenite::error::ProtocolError;
use tungstenite::{Message, WebSocket};

use super::wire::{FrameReader, RemoteWireError, WireMessage, decode_frame, encode_frame};

const READ_BUF_SIZE: usize = 8192;

/// Stream adapter that caps [`Read::read`] to at most one underlying call per
/// poll so `tungstenite`'s frame reader yields between reads instead of
/// blocking past caller deadlines on a slow-dripping peer.
#[derive(Debug)]
pub struct SingleReadStream<S> {
    inner: S,
    read_budget: Option<usize>,
}

impl<S> SingleReadStream<S> {
    /// Wrap `inner` with unrestricted reads for initial protocol upgrades.
    pub fn new(inner: S) -> Self {
        Self {
            inner,
            read_budget: None,
        }
    }

    /// Borrow the underlying stream.
    pub fn get_ref(&self) -> &S {
        &self.inner
    }

    /// Allow at most one underlying [`Read::read`] during the upcoming poll;
    /// subsequent reads return [`io::ErrorKind::WouldBlock`] until armed again.
    pub(crate) fn arm_single_read(&mut self) {
        self.read_budget = Some(1);
    }

    /// Disallow underlying reads until the next [`Self::arm_single_read`].
    pub(crate) fn disarm(&mut self) {
        self.read_budget = Some(0);
    }
}

impl<S: Read> Read for SingleReadStream<S> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if let Some(remaining) = &mut self.read_budget {
            if *remaining == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::WouldBlock,
                    "single read budget exhausted",
                ));
            }
            *remaining -= 1;
        }
        self.inner.read(buf)
    }
}

impl<S: Write> Write for SingleReadStream<S> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.inner.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// Poll one remote inspection message from a WebSocket wrapped in
/// [`SingleReadStream`], performing at most one underlying read so callers
/// regain control to check timeouts and stop flags even when a peer drips bytes.
pub fn poll_websocket_message<S: Read + Write>(
    socket: &mut WebSocket<SingleReadStream<S>>,
    max_len: usize,
) -> Result<Option<WireMessage>, RemoteWireError> {
    socket.get_mut().arm_single_read();
    let result = socket.read();
    socket.get_mut().disarm();
    match result {
        Ok(Message::Binary(bytes)) => decode_frame(&bytes, max_len).map(Some),
        Ok(Message::Ping(payload)) => socket
            .send(Message::Pong(payload))
            .map(|()| None)
            .map_err(|err| RemoteWireError::Codec(err.to_string())),
        Ok(Message::Pong(_) | Message::Frame(_)) => Ok(None),
        Ok(Message::Close(_)) => Err(RemoteWireError::IO(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "websocket peer closed connection",
        ))),
        Ok(Message::Text(_)) => Err(RemoteWireError::Codec("unexpected text websocket frame".to_owned())),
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
            "websocket peer closed connection",
        ))),
        Err(err) => Err(RemoteWireError::Codec(err.to_string())),
    }
}

/// Bidirectional stream carrying length-prefixed remote inspection messages.
pub(crate) enum WireStream {
    Tcp {
        stream: TcpStream,
        reader: FrameReader,
        scratch: Vec<u8>,
    },
    WebSocket {
        socket: Box<WebSocket<SingleReadStream<TcpStream>>>,
    },
}

impl WireStream {
    pub(crate) fn from_tcp(stream: TcpStream) -> Self {
        Self::Tcp {
            stream,
            reader: FrameReader::new(),
            scratch: vec![0u8; READ_BUF_SIZE],
        }
    }

    pub(crate) fn from_websocket(socket: WebSocket<SingleReadStream<TcpStream>>) -> Self {
        Self::WebSocket {
            socket: Box::new(socket),
        }
    }

    pub(crate) fn configure_timeouts(&mut self, read_timeout: Duration, write_timeout: Duration) -> io::Result<()> {
        let stream = self.tcp_stream();
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(read_timeout))?;
        stream.set_write_timeout(Some(write_timeout))?;
        Ok(())
    }

    fn tcp_stream(&self) -> &TcpStream {
        match self {
            Self::Tcp { stream, .. } => stream,
            Self::WebSocket { socket } => socket.get_ref().get_ref(),
        }
    }

    pub(crate) fn send(&mut self, msg: &WireMessage) -> Result<(), RemoteWireError> {
        let frame = encode_frame(msg)?;
        match self {
            Self::Tcp { stream, .. } => {
                stream.write_all(&frame)?;
                stream.flush()?;
                Ok(())
            }
            Self::WebSocket { socket } => socket
                .send(Message::Binary(frame.into()))
                .map_err(|err| RemoteWireError::Codec(err.to_string())),
        }
    }

    /// Poll for one complete message without discarding partial bytes on timeout.
    pub(crate) fn poll_recv(&mut self, max_len: usize) -> Result<Option<WireMessage>, RemoteWireError> {
        match self {
            Self::Tcp {
                stream,
                reader,
                scratch,
            } => {
                if let Some(msg) = reader.next_frame(max_len)? {
                    return Ok(Some(msg));
                }
                match stream.read(scratch) {
                    Ok(0) => Err(RemoteWireError::IO(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "peer closed connection",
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
            Self::WebSocket { socket } => poll_websocket_message(socket.as_mut(), max_len),
        }
    }
}

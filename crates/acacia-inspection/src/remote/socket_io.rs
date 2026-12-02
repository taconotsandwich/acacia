//! Shared blocking/timed-out TCP and WebSocket frame I/O used by client and server.

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use tungstenite::Message;
use tungstenite::WebSocket;

use super::wire::{FrameReader, RemoteWireError, WireMessage, encode_frame};

const READ_BUF_SIZE: usize = 8192;

/// Bidirectional stream carrying length-prefixed remote inspection messages.
pub(crate) enum WireStream {
    Tcp {
        stream: TcpStream,
        reader: FrameReader,
        scratch: Vec<u8>,
    },
    WebSocket {
        socket: Box<WebSocket<TcpStream>>,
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

    pub(crate) fn from_websocket(socket: WebSocket<TcpStream>) -> Self {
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
            Self::WebSocket { socket } => socket.get_ref(),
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
                loop {
                    match stream.read(scratch) {
                        Ok(0) => {
                            return Err(RemoteWireError::Io(io::Error::new(
                                io::ErrorKind::UnexpectedEof,
                                "peer closed connection",
                            )));
                        }
                        Ok(n) => {
                            reader.push_bytes(&scratch[..n]);
                            if let Some(msg) = reader.next_frame(max_len)? {
                                return Ok(Some(msg));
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
            Self::WebSocket { socket } => loop {
                match socket.read() {
                    Ok(Message::Binary(bytes)) => {
                        return super::wire::decode_frame(&bytes, max_len).map(Some);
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
                            "websocket peer closed connection",
                        )));
                    }
                    Ok(Message::Text(_)) => {
                        return Err(RemoteWireError::Codec("unexpected text websocket frame".to_owned()));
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
                            "websocket peer closed connection",
                        )));
                    }
                    Err(err) => return Err(RemoteWireError::Codec(err.to_string())),
                }
            },
        }
    }
}

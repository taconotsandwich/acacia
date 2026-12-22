use std::{
    io::{self, Chain, Cursor, Read, Write},
    net::TcpStream,
    sync::Arc,
};

use crate::response::WebBundleResponse;

/// What the owner of a server answers ahead of the files of the bundle.
///
/// Every request is offered from the thread of its own connection, so a call
/// that waits holds up no other request, but `WebBundleServer::stop` waits for
/// it to return.
pub trait WebBundleRoutes: Send + Sync {
    /// Answers a request, or gives `None` for one that is not its own.
    ///
    /// `path` is as the client sent it, still percent-encoded, without its
    /// query. The body of an answer to `HEAD` is measured but not sent.
    fn answer(&self, method: &str, path: &str, body: &[u8]) -> Option<WebBundleResponse> {
        let _ = (method, path, body);
        None
    }

    /// Takes over a connection that asks for a WebSocket, or gives `stream`
    /// back unread to refuse it.
    ///
    /// The request is still to be read from `stream`, and no response has been
    /// sent. A connection that is taken belongs to the routes: the server
    /// neither closes it nor waits for it. The routes come as an `Arc` so that
    /// the thread that goes on to serve the connection can hold them.
    fn upgrade(self: Arc<Self>, path: &str, stream: ReplayStream) -> Result<(), ReplayStream> {
        let _ = path;
        Err(stream)
    }
}

/// A TCP stream that first gives again the bytes already read from it.
pub struct ReplayStream(Chain<Cursor<Vec<u8>>, TcpStream>);

impl ReplayStream {
    /// Gives `read` before what `stream` still holds.
    pub fn new(read: Vec<u8>, stream: TcpStream) -> Self {
        Self(Cursor::new(read).chain(stream))
    }

    /// The stream itself, to set its options.
    pub fn get_ref(&self) -> &TcpStream {
        self.0.get_ref().1
    }

    /// The bytes to give again, and the stream they were read from.
    pub(crate) fn into_parts(self) -> (Vec<u8>, TcpStream) {
        let (read, stream) = self.0.into_inner();
        (read.into_inner(), stream)
    }
}

impl Read for ReplayStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

impl Write for ReplayStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.get_ref().write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.get_ref().flush()
    }
}

use std::{
    io::{self, Read, Write},
    net::{Shutdown, TcpStream},
};

/// How much a client may still send once it has its answer.
const MAX_DISCARDED_BYTES: u64 = 64 * 1024 * 1024;

/// An answer to one request. The server adds the headers every response has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebBundleResponse {
    pub status: u16,
    pub content_type: &'static str,
    pub body: Vec<u8>,
}

impl WebBundleResponse {
    /// An error response whose text is the reason of its status.
    pub(crate) fn error(status: u16) -> Self {
        Self {
            status,
            content_type: "text/plain; charset=utf-8",
            body: reason(status).into(),
        }
    }

    /// Sends the response, without its body when it answers `HEAD`, and ends
    /// the connection.
    pub(crate) fn send(&self, mut stream: &TcpStream, answers_head: bool) -> io::Result<()> {
        let head = format!(
            "HTTP/1.1 {} {}\r\n\
             Content-Type: {}\r\n\
             Content-Length: {}\r\n\
             Cache-Control: no-store\r\n\
             X-Content-Type-Options: nosniff\r\n\
             Cross-Origin-Opener-Policy: same-origin\r\n\
             Cross-Origin-Embedder-Policy: require-corp\r\n\
             Cross-Origin-Resource-Policy: same-origin\r\n\
             Connection: close\r\n\r\n",
            self.status,
            reason(self.status),
            self.content_type,
            self.body.len()
        );
        stream.write_all(head.as_bytes())?;
        if !answers_head {
            stream.write_all(&self.body)?;
        }
        // Closing a connection that holds unread bytes resets it, which can
        // take the response away before the client has read it. So the client,
        // which this tells that the response is over, gets to close first.
        let _ = stream.shutdown(Shutdown::Write);
        let _ = io::copy(&mut stream.take(MAX_DISCARDED_BYTES), &mut io::sink());
        Ok(())
    }
}

/// The reason phrase of a status, empty for one the server never sends itself.
fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Content Too Large",
        414 => "URI Too Long",
        431 => "Request Header Fields Too Large",
        _ => "",
    }
}

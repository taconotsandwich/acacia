use std::{
    io::{self, BufRead, BufReader, Read},
    net::TcpStream,
};

use crate::response::WebBundleResponse;

const MAX_REQUEST_LINE_BYTES: usize = 8192;
const MAX_HEAD_BYTES: usize = 64 * 1024;
const MAX_BODY_BYTES: usize = 16 * 1024 * 1024;

/// Why a connection gave no request to answer.
pub(crate) enum RequestError {
    /// The request breaks a rule or a limit; this status says which.
    Rejected(u16),
    IO(io::Error),
}

impl From<io::Error> for RequestError {
    fn from(error: io::Error) -> Self {
        Self::IO(error)
    }
}

impl RequestError {
    /// Answers a rejected request, or gives back the error that ended the
    /// connection.
    pub(crate) fn answer(self, stream: &TcpStream, received: &[u8]) -> io::Result<()> {
        match self {
            Self::Rejected(status) => WebBundleResponse::error(status).send(stream, asks_for_head(received)),
            Self::IO(error) => Err(error),
        }
    }
}

/// The request line and headers of a request.
pub(crate) struct RequestHead {
    pub(crate) method: String,
    /// The target up to its query, still percent-encoded.
    pub(crate) path: String,
    pub(crate) asks_for_websocket: bool,
    /// How many of the received bytes come before the body.
    len: usize,
    content_length: usize,
}

impl RequestHead {
    /// Reads from `stream` into `received` until a request's head is whole,
    /// along with whatever of its body came at the same time. `None` stands for
    /// a connection that closed without sending anything.
    pub(crate) fn read(stream: &TcpStream, received: &mut Vec<u8>) -> Result<Option<Self>, RequestError> {
        let mut reader = BufReader::new(stream);
        loop {
            let line_start = received.len();
            let room = MAX_HEAD_BYTES - line_start;
            reader.by_ref().take(room as u64).read_until(b'\n', received)?;
            let line = &received[line_start..];
            let text = line.strip_suffix(b"\n").unwrap_or(line);
            let text = text.strip_suffix(b"\r").unwrap_or(text);
            if line_start == 0 && text.len() > MAX_REQUEST_LINE_BYTES {
                return Err(RequestError::Rejected(414));
            }
            if !line.ends_with(b"\n") {
                return match received.len() {
                    0 => Ok(None),
                    MAX_HEAD_BYTES => Err(RequestError::Rejected(431)),
                    _ => Err(RequestError::Rejected(400)),
                };
            }
            if text.is_empty() {
                break;
            }
        }
        let head = Self::parse(received)?;
        received.extend_from_slice(reader.buffer());
        Ok(Some(head))
    }

    fn parse(head: &[u8]) -> Result<Self, RequestError> {
        let malformed = || RequestError::Rejected(400);
        let text = str::from_utf8(head).map_err(|_| malformed())?;
        let mut lines = text.lines();
        let mut words = lines.next().unwrap_or_default().split_ascii_whitespace();
        let (Some(method), Some(target), Some(version), None) =
            (words.next(), words.next(), words.next(), words.next())
        else {
            return Err(malformed());
        };
        if !version.starts_with("HTTP/") {
            return Err(malformed());
        }

        let mut content_length = 0;
        let mut asks_for_websocket = false;
        for (name, value) in lines.filter_map(|line| line.split_once(':')) {
            match name.trim().to_ascii_lowercase().as_str() {
                "content-length" => content_length = value.trim().parse().map_err(|_| malformed())?,
                // Only a body whose length is stated ahead is read.
                "transfer-encoding" => return Err(malformed()),
                "upgrade" => asks_for_websocket = method == "GET" && value.trim().eq_ignore_ascii_case("websocket"),
                _ => {}
            }
        }
        if content_length > MAX_BODY_BYTES {
            return Err(RequestError::Rejected(413));
        }
        Ok(Self {
            method: method.to_owned(),
            path: target.split(['?', '#']).next().unwrap_or(target).to_owned(),
            asks_for_websocket,
            len: head.len(),
            content_length,
        })
    }

    /// Reads the body, which starts in `received` and goes on in `stream`.
    pub(crate) fn read_body(&self, received: &[u8], stream: &TcpStream) -> Result<Vec<u8>, RequestError> {
        let mut body = Vec::new();
        received[self.len..]
            .chain(stream)
            .take(self.content_length as u64)
            .read_to_end(&mut body)?;
        if body.len() < self.content_length {
            return Err(RequestError::Rejected(400));
        }
        Ok(body)
    }
}

/// Whether a request, whole or not, is a `HEAD`, whose answer has no body.
pub(crate) fn asks_for_head(received: &[u8]) -> bool {
    received
        .split(u8::is_ascii_whitespace)
        .find(|word| !word.is_empty())
        .is_some_and(|method| method == b"HEAD")
}

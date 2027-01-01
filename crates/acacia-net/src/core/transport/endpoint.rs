//! Where a peer listens or connects, and the text form of it.

use std::fmt;
use std::net::Ipv6Addr;
#[cfg(any(feature = "quic", feature = "websocket"))]
use std::net::SocketAddr;
use std::str::FromStr;

use crate::core::error::NetError;

/// The transport a [`NetworkEndpoint`] speaks.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum NetworkTransportKind {
    /// No transport. No endpoint has it.
    #[default]
    Unspecified = 0,
    Quic = 1,
    WebSocket = 2,
    /// The transport of server options whose listeners differ in theirs. No
    /// endpoint has it.
    MultipleListeners = 3,
}

/// A transport, a host, a port and, for a WebSocket, a path.
///
/// The text form, read by `FromStr` and written by `Display`, is
/// `quic://<host>:<port>`, `ws://<host>:<port><path>` or
/// `wss://<host>:<port><path>`, with an IPv6 host in brackets. The error for a
/// refused text does not repeat it, because it can come from a launch value,
/// and a launch value can be a secret.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct NetworkEndpoint {
    transport: NetworkTransportKind,
    host: String,
    port: u16,
    path: String,
    secure: bool,
}

impl NetworkEndpoint {
    /// A QUIC endpoint, which is always secure and has no path.
    pub fn quic(host: &str, port: u16) -> Result<Self, NetError> {
        Ok(Self {
            transport: NetworkTransportKind::Quic,
            host: checked_host(host)?,
            port,
            path: String::new(),
            secure: true,
        })
    }

    /// A WebSocket endpoint, over TLS when `secure`. A blank `path` is `/`,
    /// and a path without its leading `/` gets one.
    pub fn websocket(host: &str, port: u16, path: &str, secure: bool) -> Result<Self, NetError> {
        let path = path.trim();
        if path.contains(|character: char| matches!(character, '?' | '#') || character.is_control()) {
            return Err(NetError::Transport(
                "a WebSocket endpoint path has no query, fragment or control character".into(),
            ));
        }
        let root = if path.starts_with('/') { "" } else { "/" };
        Ok(Self {
            transport: NetworkTransportKind::WebSocket,
            host: checked_host(host)?,
            port,
            path: format!("{root}{path}"),
            secure,
        })
    }

    /// Where a listener is bound. The listener has its own rules for `path`,
    /// and it has accepted this one.
    #[cfg(any(feature = "quic", feature = "websocket"))]
    pub(crate) fn bound(transport: NetworkTransportKind, address: SocketAddr, path: String, secure: bool) -> Self {
        Self {
            transport,
            host: address.ip().to_string(),
            port: address.port(),
            path,
            secure,
        }
    }

    pub fn transport(&self) -> NetworkTransportKind {
        self.transport
    }

    /// The name or IP address, an IPv6 address without brackets.
    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// The path a WebSocket endpoint serves, empty for QUIC.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Whether the transport is encrypted: always for QUIC, `wss://` for a
    /// WebSocket.
    pub fn secure(&self) -> bool {
        self.secure
    }
}

/// What an open transport listens on.
#[derive(Clone, Default)]
pub(crate) struct BoundListeners {
    /// In listener order, each with the port the system gave it.
    pub(crate) endpoints: Vec<NetworkEndpoint>,
    /// The DER certificate generated for `net.quic.identity=dev`, which a
    /// client has to be told because nothing else vouches for it.
    #[cfg(feature = "quic")]
    pub(crate) development_certificate: Option<Vec<u8>>,
}

impl FromStr for NetworkEndpoint {
    type Err = NetError;

    fn from_str(text: &str) -> Result<Self, NetError> {
        let (scheme, rest) = text.trim().split_once("://").ok_or_else(invalid_text)?;
        let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
        let (host, port) = authority.rsplit_once(':').ok_or_else(invalid_text)?;
        let host = written_host(host).ok_or_else(invalid_text)?;
        // `u16::from_str` also takes a leading `+`.
        if !port.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(invalid_text());
        }
        let port = port.parse().map_err(|_| invalid_text())?;
        match scheme.to_ascii_lowercase().as_str() {
            "quic" if matches!(path, "" | "/") => Self::quic(host, port),
            "ws" => Self::websocket(host, port, path, false),
            "wss" => Self::websocket(host, port, path, true),
            _ => Err(invalid_text()),
        }
    }
}

impl fmt::Display for NetworkEndpoint {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let scheme = match self.transport {
            NetworkTransportKind::WebSocket if self.secure => "wss",
            NetworkTransportKind::WebSocket => "ws",
            _ => "quic",
        };
        let Self { host, port, path, .. } = self;
        if host.contains(':') {
            write!(formatter, "{scheme}://[{host}]:{port}{path}")
        } else {
            write!(formatter, "{scheme}://{host}:{port}{path}")
        }
    }
}

fn invalid_text() -> NetError {
    NetError::Transport(
        "a network endpoint is `quic://<host>:<port>`, `ws://<host>:<port>[/path]` or `wss://<host>:<port>[/path]`, \
         with an IPv6 host in brackets and no user info, query or fragment"
            .into(),
    )
}

/// A host given in code: trimmed, an IPv6 address with or without brackets.
fn checked_host(host: &str) -> Result<String, NetError> {
    let host = host.trim();
    if host.parse::<Ipv6Addr>().is_ok() {
        return Ok(host.to_owned());
    }
    written_host(host)
        .map(str::to_owned)
        .ok_or_else(|| NetError::Transport("a network endpoint host is a name or an IP address".into()))
}

/// The address a listener binds: an IP address, an IPv6 one with or without
/// brackets, because a listener binds an address and not a name.
#[cfg(any(feature = "quic", feature = "websocket"))]
pub(crate) fn bind_address(host: &str, port: u16) -> Result<SocketAddr, NetError> {
    let host = host.trim();
    let address = host
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .filter(|address| address.contains(':'))
        .unwrap_or(host);
    address
        .parse()
        .map(|ip| SocketAddr::new(ip, port))
        .map_err(|_| NetError::Transport("a listener host is an IP address, such as `127.0.0.1` or `[::]`".into()))
}

/// The host a text form writes: an IPv6 address in brackets, or a name or IPv4
/// address, neither of which holds a character that has a meaning in the form.
fn written_host(host: &str) -> Option<&str> {
    if let Some(bracketed) = host.strip_prefix('[') {
        return bracketed
            .strip_suffix(']')
            .filter(|address| address.parse::<Ipv6Addr>().is_ok());
    }
    let is_name = !host.is_empty()
        && host
            .chars()
            .all(|character| character.is_alphanumeric() || matches!(character, '-' | '.' | '_'));
    is_name.then_some(host)
}

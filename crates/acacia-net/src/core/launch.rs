//! The launch values that configure a session.
//!
//! An error names the launch key and the form it takes, never the value: a
//! launch value can be a secret.

use std::net::{IpAddr, SocketAddr};

use acacia_app::LaunchValues;
#[cfg(feature = "quic")]
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
#[cfg(feature = "quic")]
use rustls::pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject};
#[cfg(feature = "quic")]
use zeroize::Zeroizing;

#[cfg(feature = "quic")]
use crate::core::auth::NetworkCredentials;
use crate::core::error::NetError;
use crate::core::join_ticket::JoinTicketAuthenticator;
#[cfg(feature = "quic")]
use crate::core::transport::client::NetworkClientOptions;
use crate::core::transport::endpoint::{NetworkEndpoint, NetworkTransportKind};
use crate::core::transport::listeners::{NetworkListener, NetworkServerOptions};
#[cfg(feature = "quic")]
use crate::core::transport::quic::{NetworkServerIdentity, QuicClientTrust, QuicLocalDevelopmentIdentity};
#[cfg(feature = "websocket")]
use crate::core::transport::websocket::WebSocketServerSecurity;

const LISTEN_KEY: &str = "net.listen";
const LISTEN_FORM: &str = "1 to 8 endpoints separated by commas, each `quic://<ip>:<port>` or \
                           `ws://<ip>:<port>[/path]`, such as `quic://127.0.0.1:0`";
#[cfg(feature = "quic")]
const QUIC_IDENTITY_KEY: &str = "net.quic.identity";
#[cfg(feature = "quic")]
const QUIC_IDENTITY_FORM: &str = "`dev` or `<certificate file>,<key file>` in PEM";
#[cfg(feature = "websocket")]
const WS_ORIGINS_KEY: &str = "net.ws.origins";
#[cfg(feature = "websocket")]
const WS_ORIGINS_FORM: &str = "at most 64 `http://` or `https://` origins separated by commas, such as \
                               `https://game.example`";
#[cfg(feature = "quic")]
const CONNECT_KEY: &str = "net.connect";
#[cfg(feature = "quic")]
const CONNECT_FORM: &str = "one `quic://<host>:<port>` endpoint with a port other than 0, such as \
                            `quic://127.0.0.1:7777`";
#[cfg(feature = "quic")]
const QUIC_TRUST_KEY: &str = "net.quic.trust";
#[cfg(feature = "quic")]
const QUIC_TRUST_FORM: &str = "`webpki` or `pin:<certificate>`, the server's DER certificate in base64url without \
                               padding";

impl NetworkServerOptions {
    /// The listeners the launch values describe, which admit the clients
    /// `authenticator` accepts.
    ///
    /// - `net.listen` is 1 to 8 endpoints separated by commas, each
    ///   `quic://<ip>:<port>` or `ws://<ip>:<port>[/path]`. Port 0 takes a free
    ///   port. The key is required.
    /// - `net.quic.identity` is `dev`, a self-signed identity generated for
    ///   `localhost`, `127.0.0.1` and `::1`, or
    ///   `<certificate file>,<key file>` in PEM. Without the key, a QUIC
    ///   listener starts only after `with_quic_identity` gave it an identity.
    /// - `net.ws.origins` is the browser origins every WebSocket listener
    ///   accepts, separated by commas.
    ///
    /// The keys of a transport that `net.listen` does not name are not read. A
    /// WebSocket listener has the local development security, which refuses an
    /// address that is not loopback, until `with_websocket_security` replaces
    /// it.
    pub fn from_launch(values: &LaunchValues, authenticator: JoinTicketAuthenticator) -> Result<Self, NetError> {
        let listeners = required(values, LISTEN_KEY, LISTEN_FORM)?
            .split(',')
            .map(listener)
            .collect::<Result<_, _>>()?;
        let mut options = Self::new(listeners, authenticator).map_err(|_| needs(LISTEN_KEY, LISTEN_FORM))?;
        #[cfg(feature = "quic")]
        if options.has_quic_listener()
            && let Some(text) = values.get(QUIC_IDENTITY_KEY)
        {
            options = options.with_quic_identity(server_identity(text)?);
        }
        #[cfg(feature = "websocket")]
        if let Some(text) = values.get(WS_ORIGINS_KEY) {
            let origins: Vec<String> = text.split(',').map(|origin| origin.trim().to_owned()).collect();
            options = options
                .with_websocket_origins(&origins)
                .map_err(|_| needs(WS_ORIGINS_KEY, WS_ORIGINS_FORM))?;
        }
        Ok(options)
    }
}

#[cfg(feature = "quic")]
impl NetworkClientOptions {
    /// The server the launch values name, which `credentials` are presented to.
    ///
    /// - `net.connect` is one `quic://<host>:<port>` endpoint. The host is also
    ///   the name the server's certificate has to be valid for. The key is
    ///   required.
    /// - `net.quic.trust` is `webpki`, which is also the meaning of a missing
    ///   key, or `pin:<certificate>`: the one DER certificate to trust, in
    ///   base64url without padding.
    pub fn from_launch(values: &LaunchValues, credentials: NetworkCredentials) -> Result<Self, NetError> {
        let connect_error = || needs(CONNECT_KEY, CONNECT_FORM);
        let endpoint: NetworkEndpoint = required(values, CONNECT_KEY, CONNECT_FORM)?
            .parse()
            .map_err(|_| connect_error())?;
        if endpoint.transport() == NetworkTransportKind::WebSocket {
            return Err(NetError::Transport(format!(
                "launch key `{CONNECT_KEY}` takes no `ws://` or `wss://` endpoint, because Rust has no WebSocket \
                 client: it needs {CONNECT_FORM}"
            )));
        }
        if endpoint.port() == 0 {
            return Err(connect_error());
        }
        let webpki = QuicClientTrust::webpki(endpoint.host()).map_err(|_| connect_error())?;
        let quic_trust = match values.get(QUIC_TRUST_KEY) {
            None | Some("webpki") => webpki,
            Some(text) => pinned_trust(endpoint.host(), text).ok_or_else(|| needs(QUIC_TRUST_KEY, QUIC_TRUST_FORM))?,
        };
        Ok(Self {
            endpoint,
            quic_trust,
            credentials,
        })
    }
}

fn needs(key: &str, form: &str) -> NetError {
    NetError::Transport(format!("launch key `{key}` needs {form}"))
}

fn required<'a>(values: &'a LaunchValues, key: &str, form: &str) -> Result<&'a str, NetError> {
    values
        .get(key)
        .ok_or_else(|| NetError::Transport(format!("launch key `{key}` is not set: it needs {form}")))
}

/// One endpoint of `net.listen`. Its host is an IP address, because a listener
/// binds an address and not a name.
fn listener(text: &str) -> Result<NetworkListener, NetError> {
    let form_error = || needs(LISTEN_KEY, LISTEN_FORM);
    let endpoint: NetworkEndpoint = text.parse().map_err(|_| form_error())?;
    let address = endpoint
        .host()
        .parse::<IpAddr>()
        .map(|ip| SocketAddr::new(ip, endpoint.port()))
        .map_err(|_| form_error());
    match endpoint.transport() {
        #[cfg(feature = "quic")]
        NetworkTransportKind::Quic => address.map(NetworkListener::quic_without_identity),
        #[cfg(feature = "websocket")]
        NetworkTransportKind::WebSocket if endpoint.secure() => Err(NetError::Transport(format!(
            "launch key `{LISTEN_KEY}` takes no `wss://` endpoint: listen on `ws://` and set the security in code \
             with `NetworkServerOptions::with_websocket_security`"
        ))),
        #[cfg(feature = "websocket")]
        NetworkTransportKind::WebSocket => {
            NetworkListener::websocket(address?, endpoint.path(), WebSocketServerSecurity::local_development())
                .map_err(|_| form_error())
        }
        #[cfg(not(all(feature = "quic", feature = "websocket")))]
        _ => Err(NetError::Transport(format!(
            "launch key `{LISTEN_KEY}` names a transport that this build leaves out"
        ))),
    }
}

#[cfg(feature = "quic")]
fn server_identity(text: &str) -> Result<NetworkServerIdentity, NetError> {
    if text.trim() == "dev" {
        return QuicLocalDevelopmentIdentity::generate_loopback()
            .map(|development| development.server_identity())
            .map_err(identity_error);
    }
    let mut files = text.split(',').map(str::trim);
    let (Some(certificates), Some(key), None) = (files.next(), files.next(), files.next()) else {
        return Err(needs(QUIC_IDENTITY_KEY, QUIC_IDENTITY_FORM));
    };
    let certificates = CertificateDer::pem_slice_iter(&identity_file("certificate", certificates)?)
        .map(|certificate| certificate.map(|certificate| certificate.to_vec()))
        .collect::<Result<_, _>>()
        .map_err(|_| identity_error("the certificate file is not PEM"))?;
    let key = PrivateKeyDer::from_pem_slice(&identity_file("key", key)?)
        .map(Zeroizing::new)
        .map_err(|_| identity_error("the key file holds no PEM private key"))?;
    NetworkServerIdentity::from_der_detailed(certificates, key.secret_der().to_vec()).map_err(identity_error)
}

#[cfg(feature = "quic")]
fn identity_file(role: &str, path: &str) -> Result<Zeroizing<Vec<u8>>, NetError> {
    std::fs::read(path)
        .map(Zeroizing::new)
        .map_err(|error| identity_error(format_args!("the {role} file cannot be read: {error}")))
}

#[cfg(feature = "quic")]
fn identity_error(problem: impl std::fmt::Display) -> NetError {
    NetError::Transport(format!("launch key `{QUIC_IDENTITY_KEY}`: {problem}"))
}

#[cfg(feature = "quic")]
fn pinned_trust(server_name: &str, text: &str) -> Option<QuicClientTrust> {
    let certificate = URL_SAFE_NO_PAD.decode(text.strip_prefix("pin:")?).ok()?;
    QuicClientTrust::pinned_certificate(server_name, certificate).ok()
}

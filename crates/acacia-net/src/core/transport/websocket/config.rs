use std::sync::Arc;

use rustls::pki_types::{CertificateDer, PrivateKeyDer};

use crate::core::error::NetError;

/// TLS and deployment security mode for a WebSocket server listener.
#[derive(Clone)]
pub struct WebSocketServerSecurity {
    pub(super) kind: WebSocketSecurityKind,
}

#[derive(Clone)]
pub(super) enum WebSocketSecurityKind {
    Tls(Arc<rustls::ServerConfig>),
    TlsProxy,
    Loopback,
}

impl WebSocketServerSecurity {
    /// Terminate TLS directly on the WebSocket listener using a DER certificate
    /// chain and DER private key.
    pub fn tls(certificates: Vec<Vec<u8>>, private_key: Vec<u8>) -> Result<Self, NetError> {
        let private_key = zeroize::Zeroizing::new(private_key);
        let private_key = PrivateKeyDer::try_from(private_key.as_slice())
            .map_err(|error| NetError::Transport(error.to_owned()))?
            .clone_key();
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let tls = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|error| NetError::Transport(error.to_string()))?
            .with_no_client_auth()
            .with_single_cert(
                certificates.into_iter().map(CertificateDer::from).collect(),
                private_key,
            )
            .map_err(|error| NetError::Transport(error.to_string()))?;
        Ok(Self {
            kind: WebSocketSecurityKind::Tls(Arc::new(tls)),
        })
    }

    /// Accept plain WebSocket upgrades behind a trusted TLS-terminating reverse proxy.
    pub fn behind_tls_proxy() -> Self {
        Self {
            kind: WebSocketSecurityKind::TlsProxy,
        }
    }

    /// Accept unencrypted WebSocket connections on loopback addresses only.
    pub fn local_development() -> Self {
        Self {
            kind: WebSocketSecurityKind::Loopback,
        }
    }

    /// Whether the listener itself speaks TLS. Behind a proxy it does not.
    pub(super) fn terminates_tls(&self) -> bool {
        matches!(self.kind, WebSocketSecurityKind::Tls(_))
    }

    pub(super) fn is_local_development(&self) -> bool {
        matches!(self.kind, WebSocketSecurityKind::Loopback)
    }
}

#[derive(Clone)]
pub(crate) struct WebSocketServerConfig {
    pub(super) path: String,
    pub(super) origins: Vec<String>,
    pub(super) security: WebSocketServerSecurity,
}

impl WebSocketServerConfig {
    pub(crate) fn new(path: impl Into<String>, security: WebSocketServerSecurity) -> Result<Self, NetError> {
        let path = path.into();
        if !path.starts_with('/') || path.len() > 2048 || path.contains(['?', '#', '\r', '\n']) {
            return Err(NetError::Transport("invalid WebSocket listener path".into()));
        }
        Ok(Self {
            path,
            security,
            origins: Vec::new(),
        })
    }

    pub(crate) fn set_security(&mut self, security: WebSocketServerSecurity) {
        self.security = security;
    }

    pub(crate) fn with_allowed_origins(mut self, origins: Vec<String>) -> Result<Self, NetError> {
        if origins.len() > 64
            || origins.iter().any(|origin| {
                origin.len() > 2048
                    || !(origin.starts_with("http://") || origin.starts_with("https://"))
                    || origin.contains(['\r', '\n'])
            })
        {
            return Err(NetError::Transport("invalid WebSocket origin allowlist".into()));
        }
        self.origins = origins;
        Ok(self)
    }
}

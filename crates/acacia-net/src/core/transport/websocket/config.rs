use std::sync::Arc;

use rustls::pki_types::{CertificateDer, PrivateKeyDer};

use super::super::TransportError;

#[derive(Clone)]
pub struct WebSocketServerConfig {
    pub(super) path: String,
    pub(super) origins: Vec<String>,
    pub(super) security: WebSocketSecurity,
}

#[derive(Clone)]
pub(super) enum WebSocketSecurity {
    Tls(Arc<rustls::ServerConfig>),
    TlsProxy,
    Loopback,
}

impl WebSocketServerConfig {
    pub fn tls(
        path: impl Into<String>,
        certificates: Vec<Vec<u8>>,
        private_key: Vec<u8>,
    ) -> Result<Self, TransportError> {
        let private_key = zeroize::Zeroizing::new(private_key);
        let private_key = PrivateKeyDer::try_from(private_key.as_slice())
            .map_err(|error| TransportError::Other(error.to_owned()))?
            .clone_key();
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let tls = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|error| TransportError::Other(error.to_string()))?
            .with_no_client_auth()
            .with_single_cert(
                certificates.into_iter().map(CertificateDer::from).collect(),
                private_key,
            )
            .map_err(|error| TransportError::Other(error.to_string()))?;
        Self::new(path.into(), WebSocketSecurity::Tls(Arc::new(tls)))
    }

    pub fn behind_tls_proxy(path: impl Into<String>) -> Result<Self, TransportError> {
        Self::new(path.into(), WebSocketSecurity::TlsProxy)
    }

    pub fn local_development(path: impl Into<String>) -> Result<Self, TransportError> {
        Self::new(path.into(), WebSocketSecurity::Loopback)
    }

    pub fn with_allowed_origins(mut self, origins: Vec<String>) -> Result<Self, TransportError> {
        if origins.len() > 64
            || origins.iter().any(|origin| {
                origin.len() > 2048
                    || !(origin.starts_with("http://") || origin.starts_with("https://"))
                    || origin.contains(['\r', '\n'])
            })
        {
            return Err(TransportError::Other(
                "invalid WebSocket origin allowlist".into(),
            ));
        }
        self.origins = origins;
        Ok(self)
    }

    fn new(path: String, security: WebSocketSecurity) -> Result<Self, TransportError> {
        if !path.starts_with('/') || path.len() > 2048 || path.contains(['?', '#', '\r', '\n']) {
            return Err(TransportError::Other(
                "invalid WebSocket listener path".into(),
            ));
        }
        Ok(Self {
            path,
            security,
            origins: Vec::new(),
        })
    }
}

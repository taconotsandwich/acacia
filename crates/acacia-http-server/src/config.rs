use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use acacia_app::LaunchValues;

use crate::HttpServerError;

/// The launch key holding the address a server listens on.
const LISTEN_KEY: &str = "http.listen";

#[derive(Clone, Debug)]
pub struct HttpLimits {
    pub max_request_target_bytes: usize,
    pub max_request_headers: usize,
    pub max_request_header_bytes: usize,
    pub max_request_body_bytes: usize,
    pub max_response_headers: usize,
    pub max_response_header_bytes: usize,
    pub max_response_body_bytes: usize,
    pub max_pending_requests: usize,
    pub max_pending_bytes: usize,
    pub max_connections: usize,
    pub max_concurrent_requests: usize,
    pub request_timeout: Duration,
}

impl HttpLimits {
    pub(crate) fn validate(&self) -> Result<(), HttpServerError> {
        let nonzero = [
            ("max_request_target_bytes", self.max_request_target_bytes),
            ("max_request_headers", self.max_request_headers),
            ("max_request_header_bytes", self.max_request_header_bytes),
            ("max_request_body_bytes", self.max_request_body_bytes),
            ("max_response_headers", self.max_response_headers),
            ("max_response_header_bytes", self.max_response_header_bytes),
            ("max_response_body_bytes", self.max_response_body_bytes),
            ("max_pending_requests", self.max_pending_requests),
            ("max_pending_bytes", self.max_pending_bytes),
            ("max_connections", self.max_connections),
            ("max_concurrent_requests", self.max_concurrent_requests),
        ];
        if let Some((name, _)) = nonzero.into_iter().find(|(_, value)| *value == 0) {
            return Err(HttpServerError::InvalidConfig(format!("{name} must be non-zero")));
        }
        if self.request_timeout.is_zero() {
            return Err(HttpServerError::InvalidConfig(
                "request_timeout must be non-zero".to_owned(),
            ));
        }
        if self.max_connections > tokio::sync::Semaphore::MAX_PERMITS {
            return Err(HttpServerError::InvalidConfig(format!(
                "max_connections exceeds the runtime limit of {}",
                tokio::sync::Semaphore::MAX_PERMITS
            )));
        }
        let framed = [
            ("max_request_target_bytes", self.max_request_target_bytes),
            ("max_request_headers", self.max_request_headers),
            ("max_request_header_bytes", self.max_request_header_bytes),
            ("max_request_body_bytes", self.max_request_body_bytes),
            ("max_response_headers", self.max_response_headers),
            ("max_response_header_bytes", self.max_response_header_bytes),
            ("max_response_body_bytes", self.max_response_body_bytes),
        ];
        if let Some((name, _)) = framed.into_iter().find(|(_, value)| *value > u32::MAX as usize) {
            return Err(HttpServerError::InvalidConfig(format!(
                "{name} exceeds the u32 wire-frame limit"
            )));
        }
        Ok(())
    }
}

impl Default for HttpLimits {
    fn default() -> Self {
        Self {
            max_request_target_bytes: 8 * 1024,
            max_request_headers: 64,
            max_request_header_bytes: 32 * 1024,
            max_request_body_bytes: 1024 * 1024,
            max_response_headers: 64,
            max_response_header_bytes: 32 * 1024,
            max_response_body_bytes: 4 * 1024 * 1024,
            max_pending_requests: 1_024,
            max_pending_bytes: 32 * 1024 * 1024,
            max_connections: 4_096,
            max_concurrent_requests: 2_048,
            request_timeout: Duration::from_secs(30),
        }
    }
}

#[derive(Clone, Debug)]
pub struct HttpServerOptions {
    pub bind_addr: SocketAddr,
    pub limits: HttpLimits,
    pub shutdown_grace: Duration,
}

impl HttpServerOptions {
    pub fn localhost(port: u16) -> Self {
        Self {
            bind_addr: SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port),
            ..Self::default()
        }
    }

    /// The default options, with `bind_addr` read from the launch value
    /// `http.listen` when it is set.
    ///
    /// The value is one `<ip>:<port>` address, such as `127.0.0.1:0` or
    /// `[::1]:8080`; port 0 takes a free port. Any other text is
    /// [`HttpServerError::InvalidConfig`], which names the key and not the
    /// value, because a launch value can be a secret.
    pub fn from_launch(values: &LaunchValues) -> Result<Self, HttpServerError> {
        let default = Self::default();
        Ok(Self {
            bind_addr: launch_address(values)?.unwrap_or(default.bind_addr),
            ..default
        })
    }

    pub(crate) fn validate(&self) -> Result<(), HttpServerError> {
        self.limits.validate()?;
        if self.shutdown_grace.is_zero() {
            return Err(HttpServerError::InvalidConfig(
                "shutdown_grace must be non-zero".to_owned(),
            ));
        }
        Ok(())
    }
}

/// The address `http.listen` holds, or `None` when the key is not set.
pub(crate) fn launch_address(values: &LaunchValues) -> Result<Option<SocketAddr>, HttpServerError> {
    values
        .get(LISTEN_KEY)
        .map(|value| {
            value.parse().map_err(|_| {
                HttpServerError::InvalidConfig(format!(
                    "launch key `{LISTEN_KEY}` needs one `<ip>:<port>` address, such as `127.0.0.1:0` or `[::1]:8080`"
                ))
            })
        })
        .transpose()
}

impl Default for HttpServerOptions {
    fn default() -> Self {
        Self {
            bind_addr: SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 8080),
            limits: HttpLimits::default(),
            shutdown_grace: Duration::from_secs(5),
        }
    }
}

#[cfg(test)]
#[path = "tests/config/mod.rs"]
mod tests;

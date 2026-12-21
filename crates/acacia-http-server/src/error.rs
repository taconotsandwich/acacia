use std::io;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum HttpServerError {
    #[error("HTTP server is already running")]
    AlreadyRunning,
    #[error("HTTP server is not running")]
    NotRunning,
    #[error("invalid HTTP server configuration: {0}")]
    InvalidConfig(String),
    #[error("invalid route: {0}")]
    InvalidRoute(String),
    #[error("route conflicts with an existing route")]
    DuplicateRoute,
    #[error("route is reserved by the server operations surface")]
    ReservedRoute,
    #[error("failed to bind HTTP server: {0}")]
    Bind(#[source] io::Error),
    #[error("failed to start HTTP runtime: {0}")]
    Runtime(String),
    #[error("pending HTTP request queue is full")]
    Backpressure,
    #[error("no pending HTTP request")]
    NoRequest,
    #[error("HTTP request changed between probe and copy")]
    RequestChanged,
    #[error("output buffer needs {required} bytes")]
    BufferTooSmall { required: usize },
    #[error("invalid HTTP response: {0}")]
    InvalidResponse(String),
    #[error("response belongs to a stopped or superseded server generation")]
    StaleCompletion,
}

#![forbid(unsafe_code)]

mod config;
mod error;
mod route;
mod server;
mod wire;

pub use config::{HttpLimits, HttpServerOptions};
pub use error::HttpServerError;
pub use route::{ExecutionKind, RouteId, RouteParam};
pub use server::{
    HttpHeaders, HttpPlugin, HttpResponse, HttpServer, HttpServerState, HttpServerStatus, HttpStartAdmission,
    HttpStartInfo, HttpStats, RequestAborted, RequestProbe, ServerHttpRequest, install_start_admission,
};
pub use wire::{
    HTTP_REQUEST_FRAME_MAGIC, HTTP_REQUEST_FRAME_VERSION, HTTP_RESPONSE_HEADER_FRAME_MAGIC,
    HTTP_RESPONSE_HEADER_FRAME_VERSION,
};

pub use bytes::Bytes;
pub use http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode};

pub mod engine;
pub mod script;

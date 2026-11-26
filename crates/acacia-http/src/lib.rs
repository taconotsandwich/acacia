mod config;
mod error;
mod route;
mod server;
mod wire;

#[cfg(feature = "ffi")]
pub mod ffi;

pub use config::{HttpLimits, HttpServerConfig};
pub use error::HttpError;
pub use route::{ExecutionKind, RouteId, RouteParam};
#[cfg(feature = "ffi")]
pub use server::HttpPumpCallback;
pub use server::{
    HttpPlugin, HttpRequest, HttpResponse, HttpServer, HttpServerState, HttpServerStatus,
    HttpStartAdmission, HttpStartInfo, HttpStats, RequestAborted, RequestProbe,
    install_start_admission,
};
pub use wire::{
    HTTP_REQUEST_FRAME_MAGIC, HTTP_REQUEST_FRAME_V1, HTTP_RESPONSE_HEADER_FRAME_MAGIC,
    HTTP_RESPONSE_HEADER_FRAME_V1,
};

pub use bytes::Bytes;
pub use http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode};

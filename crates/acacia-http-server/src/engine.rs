//! Engine-internal helpers for the C ABI bridge and integration tests.
//!
//! Not part of the game-facing script surface.

use std::net::SocketAddr;

use acacia_app::LaunchValues;
use http::HeaderMap;

use crate::{HttpHeaders, HttpServer, HttpServerError, RequestAborted, RequestProbe};

pub fn headers_from_map(map: HeaderMap) -> HttpHeaders {
    HttpHeaders { inner: map }
}

pub fn headers_as_map(headers: &HttpHeaders) -> &HeaderMap {
    &headers.inner
}

pub fn headers_into_map(headers: HttpHeaders) -> HeaderMap {
    headers.inner
}

/// The address the launch value `http.listen` holds, as
/// [`HttpServerOptions::from_launch`](crate::HttpServerOptions::from_launch)
/// reads it, or `None` when the key is not set.
pub fn launch_address(values: &LaunchValues) -> Result<Option<SocketAddr>, HttpServerError> {
    crate::config::launch_address(values)
}

pub fn request_probe(server: &HttpServer) -> Result<Option<RequestProbe>, HttpServerError> {
    server.request_probe()
}

pub fn copy_next_request(
    server: &HttpServer,
    generation: u64,
    request_id: u64,
    output: &mut [u8],
) -> Result<usize, HttpServerError> {
    server.copy_next_request(generation, request_id, output)
}

pub fn drain_aborted_requests(server: &HttpServer, output: &mut [RequestAborted]) -> Result<usize, HttpServerError> {
    server.drain_aborted_requests(output)
}

#[cfg(feature = "script-bridge")]
pub fn completion_wire_limits(
    server: &HttpServer,
    generation: u64,
    request_id: u64,
) -> Result<(usize, usize, usize), HttpServerError> {
    server.completion_wire_limits(generation, request_id)
}

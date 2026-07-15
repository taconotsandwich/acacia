use std::sync::atomic::Ordering;

use bytes::Bytes;
use http::header::{ALLOW, CONTENT_TYPE};
use http::{HeaderMap, HeaderValue, Method, StatusCode};
use http_body_util::Full;
use hyper::Response;

use crate::route::OperationalRoute;
use crate::{HttpError, HttpLimits};

use super::bridge::RunShared;
use super::{HttpResponse, HttpStats};

pub(super) type HttpResult = Response<Full<Bytes>>;

pub(super) fn built_in_response(
    method: &Method,
    route: OperationalRoute,
    shared: &RunShared,
) -> HttpResult {
    if *method != Method::GET {
        let mut response = plain_response(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
        response
            .headers_mut()
            .insert(ALLOW, HeaderValue::from_static("GET"));
        return response;
    }
    match route {
        OperationalRoute::Live => plain_response(StatusCode::OK, "live"),
        OperationalRoute::Ready
            if shared.accepting.load(Ordering::Acquire) && shared.ready.load(Ordering::Acquire) =>
        {
            plain_response(StatusCode::OK, "ready")
        }
        OperationalRoute::Ready => plain_response(StatusCode::SERVICE_UNAVAILABLE, "not ready"),
        OperationalRoute::Metrics => {
            let stats = shared.stats.snapshot();
            let body = format_metrics(stats);
            let mut response = plain_response(StatusCode::OK, &body);
            response.headers_mut().insert(
                CONTENT_TYPE,
                HeaderValue::from_static("text/plain; version=0.0.4; charset=utf-8"),
            );
            response
        }
    }
}

pub(super) fn reject(shared: &RunShared, status: StatusCode, message: &str) -> HttpResult {
    shared
        .stats
        .rejected_requests
        .fetch_add(1, Ordering::Relaxed);
    plain_response(status, message)
}

pub(super) fn plain_response(status: StatusCode, message: &str) -> HttpResult {
    let bytes = Bytes::copy_from_slice(message.as_bytes());
    let mut response = Response::new(Full::new(bytes));
    *response.status_mut() = status;
    response.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    response
}

pub(super) fn service_unavailable_response() -> HttpResponse {
    HttpResponse::new(StatusCode::SERVICE_UNAVAILABLE, "server is draining")
}

pub(super) fn service_unavailable_hyper_response() -> HttpResult {
    into_hyper_response(service_unavailable_response())
}

pub(super) fn into_hyper_response(response: HttpResponse) -> HttpResult {
    let mut result = Response::new(Full::new(response.body));
    *result.status_mut() = response.status;
    *result.headers_mut() = response.headers;
    result
}

pub(super) fn validate_response(
    limits: &HttpLimits,
    response: &HttpResponse,
) -> Result<(), HttpError> {
    if response.status.is_informational() {
        return Err(HttpError::InvalidResponse(
            "informational statuses cannot be a final handler response".to_owned(),
        ));
    }
    if matches!(
        response.status,
        StatusCode::NO_CONTENT | StatusCode::NOT_MODIFIED
    ) && !response.body.is_empty()
    {
        return Err(HttpError::InvalidResponse(format!(
            "status {} cannot carry a response body",
            response.status
        )));
    }
    if response.headers.len() > limits.max_response_headers {
        return Err(HttpError::InvalidResponse(format!(
            "response has more than {} headers",
            limits.max_response_headers
        )));
    }
    if header_bytes(&response.headers) > limits.max_response_header_bytes {
        return Err(HttpError::InvalidResponse(format!(
            "response headers exceed {} bytes",
            limits.max_response_header_bytes
        )));
    }
    if response.body.len() > limits.max_response_body_bytes {
        return Err(HttpError::InvalidResponse(format!(
            "response body exceeds {} bytes",
            limits.max_response_body_bytes
        )));
    }
    for name in [
        "connection",
        "content-length",
        "keep-alive",
        "proxy-authenticate",
        "proxy-authorization",
        "te",
        "trailer",
        "transfer-encoding",
        "upgrade",
    ] {
        if response.headers.contains_key(name) {
            return Err(HttpError::InvalidResponse(format!(
                "{name} is owned by the HTTP server"
            )));
        }
    }
    Ok(())
}

pub(super) fn header_bytes(headers: &HeaderMap) -> usize {
    headers
        .iter()
        .map(|(name, value)| name.as_str().len().saturating_add(value.as_bytes().len()))
        .sum()
}

fn format_metrics(stats: HttpStats) -> String {
    format!(
        concat!(
            "acacia_http_accepted_connections_total {}\n",
            "acacia_http_active_connections {}\n",
            "acacia_http_rejected_connections_total {}\n",
            "acacia_http_received_requests_total {}\n",
            "acacia_http_accepted_requests_total {}\n",
            "acacia_http_completed_requests_total {}\n",
            "acacia_http_rejected_requests_total {}\n",
            "acacia_http_timed_out_requests_total {}\n",
            "acacia_http_aborted_requests_total {}\n",
            "acacia_http_active_requests {}\n",
            "acacia_http_pending_requests {}\n",
            "acacia_http_pending_bytes {}\n",
            "acacia_http_queued_requests {}\n"
        ),
        stats.accepted_connections,
        stats.active_connections,
        stats.rejected_connections,
        stats.received_requests,
        stats.accepted_requests,
        stats.completed_requests,
        stats.rejected_requests,
        stats.timed_out_requests,
        stats.aborted_requests,
        stats.active_requests,
        stats.pending_requests,
        stats.pending_bytes,
        stats.queued_requests,
    )
}

#[cfg(test)]
mod tests {
    use http::header::CONTENT_LENGTH;

    use super::*;

    #[test]
    fn response_limits_reject_transport_owned_headers() {
        let mut response = HttpResponse::new(StatusCode::OK, "hello");
        response
            .headers
            .insert(CONTENT_LENGTH, HeaderValue::from_static("5"));
        assert!(matches!(
            validate_response(&HttpLimits::default(), &response),
            Err(HttpError::InvalidResponse(_))
        ));

        response.headers.remove(CONTENT_LENGTH);
        response
            .headers
            .insert(http::header::CONNECTION, HeaderValue::from_static("close"));
        assert!(matches!(
            validate_response(&HttpLimits::default(), &response),
            Err(HttpError::InvalidResponse(_))
        ));
    }
}

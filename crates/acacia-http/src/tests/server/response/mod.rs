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

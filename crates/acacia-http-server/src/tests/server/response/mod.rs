use super::*;

#[test]
fn response_limits_reject_transport_owned_headers() {
    let mut response = HttpResponse::new(StatusCode::OK, "hello");
    response.headers.insert("content-length", "5").unwrap();
    assert!(matches!(
        validate_response(&HttpLimits::default(), &response),
        Err(HttpServerError::InvalidResponse(_))
    ));

    response.headers.remove("content-length");
    response.headers.insert("connection", "close").unwrap();
    assert!(matches!(
        validate_response(&HttpLimits::default(), &response),
        Err(HttpServerError::InvalidResponse(_))
    ));
}

#[test]
fn http_headers_round_trip_valid_entries_and_reject_invalid_names_or_values() {
    let response = HttpResponse::new(StatusCode::OK, b"ok".as_slice())
        .with_header("x-trace", "first")
        .unwrap()
        .append_header("x-trace", "second")
        .unwrap();
    assert_eq!(response.headers.len(), 2);
    assert!(!response.headers.is_empty());
    assert!(response.headers.contains_key("x-trace"));
    assert_eq!(response.headers.get("x-trace"), Some("first"));
    assert_eq!(response.headers.get_bytes("x-trace"), Some(b"first".as_slice()));
    assert_eq!(response.headers.get_all("x-trace"), vec!["first", "second"]);
    assert_eq!(
        response.headers.entries(),
        vec![("x-trace", "first"), ("x-trace", "second")]
    );
    assert!(matches!(
        HttpResponse::new(StatusCode::OK, "").with_header("bad header", "value"),
        Err(HttpServerError::InvalidResponse(_))
    ));
    assert!(matches!(
        HttpResponse::new(StatusCode::OK, "").with_header("x-bad", "line\nbreak"),
        Err(HttpServerError::InvalidResponse(_))
    ));
}

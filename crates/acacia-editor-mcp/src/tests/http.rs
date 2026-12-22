use super::*;
use std::path::PathBuf;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::json;

async fn initialize_status(bind: &str, host: &str, origin: Option<&str>) -> StatusCode {
    let config = config(bind.parse().unwrap(), "http");
    let cancellation = config.cancellation_token.clone();
    let service = StreamableHttpService::new(
        || Ok(EditorMcpServer::new(EditorClient::new(PathBuf::from("/unused.sock")))),
        Arc::new(LocalSessionManager::default()),
        config,
    );
    let mut request = Request::post("/mcp")
        .header("host", host)
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream");
    if let Some(origin) = origin {
        request = request.header("origin", origin);
    }
    let body = json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {
            "protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": { "name": "binding-test", "version": "0" }
        }
    });
    let response = service
        .handle(request.body(Body::from(body.to_string())).unwrap())
        .await;
    cancellation.cancel();
    response.status()
}

#[tokio::test]
async fn explicit_bind_addresses_accept_matching_hosts_and_origins() {
    for address in ["127.0.0.2:8422", "192.0.2.1:8422", "[2001:db8::1]:8422"] {
        let origin = format!("http://{address}");
        assert_eq!(
            initialize_status(address, address, Some(&origin)).await,
            StatusCode::OK,
            "{address}"
        );
        assert_eq!(
            initialize_status(address, address, Some("https://untrusted.invalid")).await,
            StatusCode::FORBIDDEN,
            "{address}"
        );
    }
}

#[tokio::test]
async fn wildcard_binds_accept_native_clients_but_reject_foreign_origins() {
    for address in ["0.0.0.0:8422", "[::]:8422"] {
        assert_eq!(
            initialize_status(address, "editor.example:8422", None).await,
            StatusCode::OK
        );
        assert_eq!(
            initialize_status(address, "editor.example:8422", Some("https://untrusted.invalid")).await,
            StatusCode::FORBIDDEN
        );
    }
}

#[test]
fn a_loopback_listener_needs_a_token_only_when_one_is_supplied() {
    let dir = tempfile::tempdir().unwrap();
    let loopback: SocketAddr = "127.0.0.1:8422".parse().unwrap();
    assert_eq!(token_for(loopback, None, false, dir.path()).unwrap(), None);
    assert_eq!(
        token_for(loopback, Some("given".into()), false, dir.path())
            .unwrap()
            .unwrap()
            .as_str(),
        "given"
    );
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn an_off_loopback_listener_gets_a_fresh_private_token_file() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let wildcard: SocketAddr = "0.0.0.0:9001".parse().unwrap();
    let first = token_for(wildcard, None, false, dir.path()).unwrap().unwrap();
    let path = dir.path().join("mcp-http-9001.token");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), first.as_str());
    assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(first.as_str().len(), 64);
    assert!(first.as_str().chars().all(|digit| digit.is_ascii_hexdigit()));

    let second = token_for(wildcard, None, false, dir.path()).unwrap().unwrap();
    assert_ne!(first, second, "every start gets a token of its own");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), second.as_str());
}

#[test]
fn secrets_match_only_when_identical() {
    assert!(same_secret("abc", "abc"));
    assert!(!same_secret("abc", "abd"));
    assert!(!same_secret("abc", "abcd"));
    assert!(!same_secret("", "abc"));
}

#[test]
fn a_tls_listener_trusts_its_https_origin() {
    let config = config("127.0.0.2:8422".parse().unwrap(), "https");
    assert!(
        config
            .allowed_origins
            .iter()
            .any(|origin| origin == "https://127.0.0.2:8422"),
        "{:?}",
        config.allowed_origins
    );
}

/// With no full token, a request with no token at all would have more access than
/// one carrying the read-only token.
#[test]
fn a_read_only_token_makes_a_full_token_mandatory_even_on_loopback() {
    let dir = tempfile::tempdir().unwrap();
    let loopback: SocketAddr = "127.0.0.1:8422".parse().unwrap();
    let access = access_for(loopback, None, Some("reader".into()), dir.path()).unwrap();
    assert_eq!(access.read_only.unwrap().as_str(), "reader");
    let full = access.full.expect("a full token was generated");
    assert_eq!(
        std::fs::read_to_string(dir.path().join("mcp-http-8422.token")).unwrap(),
        full.as_str()
    );
}

#[test]
fn the_full_and_read_only_tokens_must_differ() {
    let dir = tempfile::tempdir().unwrap();
    let loopback: SocketAddr = "127.0.0.1:8422".parse().unwrap();
    assert!(matches!(
        access_for(loopback, Some("same".into()), Some("same".into()), dir.path()),
        Err(HttpTransportError::IdenticalTokens)
    ));
}

#[test]
fn plain_http_off_loopback_needs_asking_for() {
    let off_loopback: SocketAddr = "192.168.4.7:1234".parse().unwrap();
    let tls = TlsFiles {
        cert: "/cert.pem".into(),
        key: "/key.pem".into(),
    };
    for (address, tls, allow_plain, served) in [
        (off_loopback, None, false, false),
        ("0.0.0.0:9123".parse().unwrap(), None, false, false),
        (off_loopback, None, true, true),
        (off_loopback, Some(tls), false, true),
        (DEFAULT_HTTP_ADDRESS, None, false, true),
    ] {
        let options = HttpOptions {
            address,
            tls,
            allow_plain,
            token: None,
            read_only_token: None,
        };
        match options.refuse_plain_off_loopback() {
            Ok(()) => assert!(served, "{address} was not refused"),
            Err(error) => {
                assert!(!served, "{address}: {error}");
                assert!(error.to_string().contains("--allow-plain-http"), "{error}");
            }
        }
    }
}

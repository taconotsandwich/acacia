use super::*;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::json;

async fn initialize_status(bind: &str, host: &str, origin: Option<&str>) -> StatusCode {
    let config = config(bind.parse().unwrap());
    let cancellation = config.cancellation_token.clone();
    let service = StreamableHttpService::new(
        || Ok(EditorMcpServer::new(ShellProxy::new("/unused.sock".into()))),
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
            initialize_status(
                address,
                "editor.example:8422",
                Some("https://untrusted.invalid")
            )
            .await,
            StatusCode::FORBIDDEN
        );
    }
}

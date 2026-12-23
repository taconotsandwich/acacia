//! Who may reach the editor over HTTP: bearer tokens, read-only tokens, and
//! TLS.

use acacia_editor_protocol::routes::api;
use rmcp::model::{CallToolRequestParams, ClientConfig, ProtocolVersion};
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use rmcp::{ClientLifecycleMode, ClientServiceExt};
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::time::timeout;

use super::support::{DEADLINE, EditorSocket, McpProcess, tool_value};

/// Read what an HTTP process announces on stderr: the address it serves and,
/// when it wrote one, the file holding its bearer token.
async fn http_announcement(process: &mut McpProcess) -> (String, Option<std::path::PathBuf>) {
    let mut stderr = BufReader::new(process.child.stderr.take().unwrap());
    let mut token_path = None;
    loop {
        let mut line = String::new();
        timeout(DEADLINE, stderr.read_line(&mut line))
            .await
            .expect("HTTP process did not announce itself")
            .unwrap();
        let line = line.trim();
        if let Some((_, path)) = line.split_once("the token is in ") {
            token_path = Some(std::path::PathBuf::from(path));
        } else if let Some(uri) = line.strip_prefix("acacia-editor-mcp: serving MCP on ") {
            return (uri.to_owned(), token_path);
        } else {
            panic!("unexpected HTTP startup output: {line}");
        }
    }
}

/// An `initialize` POST to `address`, as it crosses the wire.
fn initialize_request(address: &str, authorization: Option<&str>) -> String {
    let body = json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {
            "protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": { "name": "token-test", "version": "0" }
        }
    })
    .to_string();
    let authorization = authorization
        .map(|value| format!("Authorization: {value}\r\n"))
        .unwrap_or_default();
    format!(
        "POST /mcp HTTP/1.1\r\nHost: {address}\r\n{authorization}Content-Type: application/json\r\nAccept: application/json, text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// The status line of an `initialize` POST to `address`.
async fn initialize_status_line(address: &str, authorization: Option<&str>) -> String {
    let request = initialize_request(address, authorization);
    timeout(DEADLINE, async {
        let mut connection = TcpStream::connect(address).await.unwrap();
        connection.write_all(request.as_bytes()).await.unwrap();
        let mut status = String::new();
        BufReader::new(connection).read_line(&mut status).await.unwrap();
        status
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn http_process_off_loopback_requires_the_token_it_wrote() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let mut process = McpProcess::start(
        &dir.path().join("unused.sock"),
        &["--http=0.0.0.0:0", "--allow-plain-http"],
    );
    let (uri, token_path) = http_announcement(&mut process).await;
    let token_path = token_path.expect("an off-loopback listener writes a token file");
    let mode = std::fs::metadata(&token_path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600, "the token file must be readable by its user alone");
    let token = std::fs::read_to_string(&token_path).unwrap();
    let port = uri
        .strip_prefix("http://0.0.0.0:")
        .and_then(|rest| rest.strip_suffix("/mcp"))
        .unwrap_or_else(|| panic!("unexpected address {uri}"));
    let address = format!("127.0.0.1:{port}");

    for (authorization, status) in [
        (None, "401"),
        (Some("Bearer wrong-token".to_owned()), "401"),
        (Some(token.clone()), "401"),
        (Some(format!("Bearer {token}")), "200"),
    ] {
        let response = initialize_status_line(&address, authorization.as_deref()).await;
        assert!(
            response.starts_with(&format!("HTTP/1.1 {status}")),
            "{authorization:?}: {response}"
        );
    }
    process.stop().await;
    std::fs::remove_file(token_path).unwrap();
}

#[tokio::test]
async fn http_process_with_a_supplied_token_requires_it_on_loopback_too() {
    let dir = tempfile::tempdir().unwrap();
    let mut process = McpProcess::start_with_token(
        &dir.path().join("unused.sock"),
        &["--http=127.0.0.1:0"],
        Some("supplied-secret"),
    );
    let (uri, token_path) = http_announcement(&mut process).await;
    assert_eq!(token_path, None, "a supplied token is never written out");
    let address = uri
        .strip_prefix("http://")
        .and_then(|rest| rest.strip_suffix("/mcp"))
        .unwrap()
        .to_owned();

    assert!(initialize_status_line(&address, None).await.starts_with("HTTP/1.1 401"));
    assert!(
        initialize_status_line(&address, Some("Bearer supplied-secret"))
            .await
            .starts_with("HTTP/1.1 200")
    );
    process.stop().await;
}

#[tokio::test]
async fn http_process_off_loopback_without_tls_refuses_to_start() {
    let dir = tempfile::tempdir().unwrap();
    let mut process = McpProcess::start(&dir.path().join("unused.sock"), &["--http=0.0.0.0:0"]);
    let status = timeout(DEADLINE, process.child.wait()).await.unwrap().unwrap();
    assert!(!status.success());
    let mut stderr = String::new();
    process
        .child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut stderr)
        .await
        .unwrap();
    assert!(stderr.contains("--allow-plain-http"), "{stderr}");
}

#[tokio::test]
async fn a_tls_listener_answers_over_tls_and_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    let certified = rcgen::generate_simple_self_signed(vec!["localhost".to_owned()]).unwrap();
    let cert = dir.path().join("cert.pem");
    let key = dir.path().join("key.pem");
    std::fs::write(&cert, certified.cert.pem()).unwrap();
    std::fs::write(&key, certified.signing_key.serialize_pem()).unwrap();
    let mut process = McpProcess::start(
        &dir.path().join("unused.sock"),
        &[
            "--http=127.0.0.1:0",
            &format!("--tls-cert={}", cert.display()),
            &format!("--tls-key={}", key.display()),
        ],
    );
    let (uri, _) = http_announcement(&mut process).await;
    let address = uri
        .strip_prefix("https://")
        .and_then(|rest| rest.strip_suffix("/mcp"))
        .unwrap_or_else(|| panic!("unexpected address {uri}"))
        .to_owned();
    let request = initialize_request(&address, None);

    let answer = timeout(DEADLINE, async {
        let mut plain = TcpStream::connect(&address).await.unwrap();
        plain.write_all(request.as_bytes()).await.unwrap();
        let mut answer = Vec::new();
        // The connection may close with a reset, which is an answer too.
        let _ = plain.read_to_end(&mut answer).await;
        answer
    })
    .await
    .unwrap();
    assert!(!answer.starts_with(b"HTTP/"), "plain HTTP was served");

    let mut roots = rustls::RootCertStore::empty();
    roots.add(certified.cert.der().clone()).unwrap();
    let config =
        rustls::ClientConfig::builder_with_provider(std::sync::Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
    let connector = tokio_rustls::TlsConnector::from(std::sync::Arc::new(config));
    let status = timeout(DEADLINE, async {
        let stream = TcpStream::connect(&address).await.unwrap();
        let mut tls = connector
            .connect("localhost".try_into().unwrap(), stream)
            .await
            .unwrap();
        tls.write_all(request.as_bytes()).await.unwrap();
        let mut status = String::new();
        BufReader::new(tls).read_line(&mut status).await.unwrap();
        status
    })
    .await
    .unwrap();
    assert!(status.starts_with("HTTP/1.1 200"), "{status}");
    process.stop().await;
}

/// What `tool` answers a client of its own that brings `token`.
async fn answered(uri: &str, token: &str, tool: &'static str, arguments: serde_json::Value) -> serde_json::Value {
    let transport = StreamableHttpClientTransport::from_config(
        StreamableHttpClientTransportConfig::with_uri(uri.to_owned()).auth_header(token),
    );
    let client = ClientConfig::default()
        .with_protocol_version(ProtocolVersion::V_2025_06_18)
        .serve_with_lifecycle(transport, ClientLifecycleMode::Initialize);
    let client = timeout(DEADLINE, client).await.unwrap().unwrap();
    let call = CallToolRequestParams::new(tool).with_arguments(arguments.as_object().unwrap().clone());
    let reply = timeout(DEADLINE, client.call_tool(call)).await.unwrap().unwrap();
    serde_json::to_value(reply).unwrap()
}

#[tokio::test]
async fn a_read_only_token_only_ever_asks_the_session_for_queries() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("editor.sock");
    let _editor = EditorSocket::start(&path);
    let mut process =
        McpProcess::start_with_tokens(&path, &["--http=127.0.0.1:0"], Some("full-secret"), Some("read-secret"));
    let (uri, token_path) = http_announcement(&mut process).await;
    assert_eq!(token_path, None, "both tokens were supplied");
    let address = uri
        .strip_prefix("http://")
        .and_then(|rest| rest.strip_suffix("/mcp"))
        .unwrap()
        .to_owned();
    for (authorization, status) in [
        (None, "401"),
        (Some("Bearer wrong-secret"), "401"),
        (Some("Bearer read-secret"), "200"),
        (Some("Bearer full-secret"), "200"),
    ] {
        let response = initialize_status_line(&address, authorization).await;
        assert!(
            response.starts_with(&format!("HTTP/1.1 {status}")),
            "{authorization:?}: {response}"
        );
    }

    let asked_with = async |token: &str, arguments: serde_json::Value| {
        let reply = answered(&uri, token, "run", arguments).await;
        tool_value(&reply)["request"]["arguments"].clone()
    };
    let run = json!({"operation":api::EDITOR_SESSION_SNAPSHOT});
    assert_eq!(asked_with("read-secret", run.clone()).await["readOnly"], true);
    assert_eq!(
        asked_with(
            "read-secret",
            json!({"operation":api::EDITOR_SESSION_SNAPSHOT,"readOnly":false})
        )
        .await["readOnly"],
        true,
        "a caller cannot talk its way out of it"
    );
    assert!(asked_with("full-secret", run).await.get("readOnly").is_none());
    process.stop().await;
}

#[tokio::test]
async fn a_read_only_token_queries_the_project_and_changes_nothing() {
    let project = tempfile::tempdir().unwrap();
    let manifest = project.path().join("acacia.toml");
    let written = "[project]\nname = 'read'\n[engine.packages]\nenabled = []\n";
    std::fs::write(&manifest, written).unwrap();
    std::fs::create_dir(project.path().join("assets")).unwrap();
    let child = McpProcess::command()
        .arg("--project")
        .arg(project.path())
        .arg("--http=127.0.0.1:0")
        .env("ACACIA_EDITOR_MCP_HTTP_READ_TOKEN", "read-secret")
        .env("ACACIA_EDITOR_MCP_HTTP_TOKEN", "full-secret")
        .spawn()
        .unwrap();
    let mut process = McpProcess { child };
    let (uri, _) = http_announcement(&mut process).await;
    let run = json!({"operation":api::PROJECT_PACKAGES_LIST});
    let job = tool_value(&answered(&uri, "read-secret", "run", run).await);
    let look = json!({"jobId":job["jobId"],"topic":"job.completed","waitMs":10_000});
    let page = tool_value(&answered(&uri, "read-secret", "observe", look).await);
    assert_eq!(page["job"]["status"], "succeeded", "{page}");

    let cancel = json!({"operation":api::EDITOR_SESSION_JOBS_CANCEL,"args":{"jobId":job["jobId"]}});
    let enable = json!({"operation":api::PROJECT_ENGINE_PACKAGES_SET_ENABLED,"args":{"enabled":["acacia-ui"]}});
    for command in [enable, cancel] {
        let refused = answered(&uri, "read-secret", "run", command.clone()).await;
        assert_eq!(refused["isError"], true, "{command}");
        let text = refused["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("read_only"), "{text}");
    }
    assert_eq!(std::fs::read_to_string(&manifest).unwrap(), written);
    process.stop().await;
}

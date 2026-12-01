use super::*;
use std::io::Read;

#[test]
fn resolves_root_and_rejects_traversal() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("index.html"), "ok").unwrap();
    let root = temp.path().canonicalize().unwrap();

    assert_eq!(resolve_request_path(&root, "/").unwrap(), root.join("index.html"));
    assert_eq!(
        resolve_request_path(&root, "/%2e%2e/secret"),
        Err(PathResolutionError::Forbidden)
    );
    assert_eq!(
        resolve_request_path(&root, "/..\\secret"),
        Err(PathResolutionError::BadRequest)
    );
}

#[test]
fn reports_browser_asset_content_types() {
    assert_eq!(content_type(Path::new("runtime.wasm")), "application/wasm");
    assert_eq!(content_type(Path::new("main.js")), "text/javascript; charset=utf-8");
    assert_eq!(content_type(Path::new("data.acaciapack")), "application/octet-stream");
}

#[test]
fn serves_get_and_head_requests() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("index.html"), "player").unwrap();
    fs::write(temp.path().join("worker.js"), "self.onmessage = () => {};").unwrap();
    let root = temp.path().canonicalize().unwrap();

    let get = request_once(&root, "GET / HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(get.starts_with("HTTP/1.1 200 OK\r\n"));
    assert!(get.ends_with("\r\n\r\nplayer"));

    let head = request_once(&root, "HEAD / HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(head.starts_with("HTTP/1.1 200 OK\r\n"));
    assert!(head.ends_with("\r\n\r\n"));
    assert!(!head.ends_with("player"));

    let worker = request_once(&root, "GET /worker.js HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert!(worker.starts_with("HTTP/1.1 200 OK\r\n"));
    for response in [&get, &head, &worker] {
        assert!(response.contains("\r\nCross-Origin-Opener-Policy: same-origin\r\n"));
        assert!(response.contains("\r\nCross-Origin-Embedder-Policy: require-corp\r\n"));
        assert!(response.contains("\r\nCross-Origin-Resource-Policy: same-origin\r\n"));
    }
}

#[test]
fn builds_default_browser_commands_for_desktop_hosts() {
    let url = "http://127.0.0.1:4321/";
    assert_eq!(
        browser_launch_command("macos", url).unwrap(),
        BrowserLaunchCommand {
            program: "open",
            args: vec![url.to_string()],
        }
    );
    assert_eq!(
        browser_launch_command("windows", url).unwrap(),
        BrowserLaunchCommand {
            program: "cmd",
            args: vec!["/C".to_string(), "start".to_string(), String::new(), url.to_string(),],
        }
    );
    assert_eq!(
        browser_launch_command("linux", url).unwrap(),
        BrowserLaunchCommand {
            program: "xdg-open",
            args: vec![url.to_string()],
        }
    );
}

#[test]
fn rejects_unknown_browser_launcher_hosts() {
    let err = browser_launch_command("unknown-os", "http://127.0.0.1/").unwrap_err();
    assert!(err.to_string().contains("--no-open"));
}

fn request_once(root: &Path, request: &str) -> String {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let root = root.to_path_buf();
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        serve_connection(stream, &root).unwrap();
    });

    let mut client = TcpStream::connect(address).unwrap();
    client.write_all(request.as_bytes()).unwrap();
    client.shutdown(std::net::Shutdown::Write).unwrap();
    let mut response = String::new();
    client.read_to_string(&mut response).unwrap();
    server.join().unwrap();
    response
}

#[test]
fn websocket_relay_bridges_player_and_remote_inspection_clients() {
    use acacia_inspection::remote::{decode_frame, encode_frame};
    use acacia_inspection::{
        ConnectionStatus, InspectToken, InspectionRecord, InspectionRequest, InspectionSnapshot, InspectionTransport,
        InspectionUnavailable, MAX_FRAME_BYTES, PROTOCOL_VERSION, PlaySessionId, RemoteEndpoint,
        RemoteInspectionClient, WireMessage, identity,
    };
    use tungstenite::Message;

    let token = InspectToken::generate();
    let relay = WebInspectRelay::bind(RunInspectConfig {
        listen_addr: "127.0.0.1:0".parse().unwrap(),
        token: token.clone(),
    })
    .unwrap();

    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("index.html"), "player").unwrap();
    let root = temp.path().canonicalize().unwrap();
    let http_listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let http_addr = http_listener.local_addr().unwrap();
    let http_relay = Arc::clone(&relay);
    let http_thread = std::thread::spawn(move || {
        serve(http_listener, &root, Some(Duration::from_secs(4)), Some(&http_relay)).unwrap();
    });

    // Simulated WASM player dialing outbound to `/__acacia/inspect/player`.
    let player_stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let player_stop_clone = Arc::clone(&player_stop);
    let player_token = token.clone();
    let session = PlaySessionId::fresh();
    let player_thread = std::thread::spawn(move || {
        let tcp = TcpStream::connect(http_addr).unwrap();
        tcp.set_read_timeout(Some(Duration::from_millis(20))).unwrap();
        let (mut ws, _) = tungstenite::client(format!("ws://{http_addr}/__acacia/inspect/player"), tcp).unwrap();
        let mut authed = false;
        while !player_stop_clone.load(std::sync::atomic::Ordering::Relaxed) {
            match ws.read() {
                Ok(Message::Binary(bytes)) => {
                    let reply = match decode_frame(&bytes, MAX_FRAME_BYTES).unwrap() {
                        WireMessage::ClientHello { token: cand, .. } => {
                            authed = player_token.verify(&cand);
                            if authed {
                                WireMessage::ServerHello {
                                    protocol_version: PROTOCOL_VERSION,
                                    session,
                                }
                            } else {
                                WireMessage::AuthRejected {
                                    reason: "bad token".to_owned(),
                                }
                            }
                        }
                        WireMessage::Capture { seq, request } if authed => {
                            let reply = if request.session != session {
                                Err(InspectionUnavailable::StaleSession {
                                    requested: request.session,
                                    answered_by: session,
                                })
                            } else {
                                Ok(InspectionSnapshot {
                                    session,
                                    domain: request.domain,
                                    frame: 1,
                                    records: vec![InspectionRecord {
                                        identity: identity(Default::default(), None),
                                        payload: request.query,
                                    }],
                                })
                            };
                            WireMessage::Reply { seq, reply }
                        }
                        WireMessage::Ping { seq } => WireMessage::Pong { seq },
                        _ => continue,
                    };
                    ws.send(Message::Binary(encode_frame(&reply).unwrap().into())).unwrap();
                }
                Ok(_) => {}
                Err(tungstenite::Error::Io(_)) => {}
                Err(_) => break,
            }
        }
    });

    let tcp_addr = relay.local_addr();
    let mut tcp_client = RemoteInspectionClient::connect(RemoteEndpoint::Tcp(tcp_addr), token.clone());
    assert_eq!(tcp_client.wait_connected(Duration::from_secs(3)), Ok(session));
    let cap = tcp_client
        .capture(InspectionRequest {
            session,
            domain: "fixture.web".to_owned(),
            query: b"via-tcp".to_vec(),
        })
        .expect("tcp through relay succeeds");
    assert_eq!(cap.records[0].payload, b"via-tcp");
    drop(tcp_client);

    let ws_url = format!("ws://{http_addr}/__acacia/inspect/client");
    let mut ws_client = RemoteInspectionClient::connect(RemoteEndpoint::WebSocket(ws_url.clone()), token);
    assert_eq!(ws_client.wait_connected(Duration::from_secs(3)), Ok(session));
    let cap_ws = ws_client
        .capture(InspectionRequest {
            session,
            domain: "fixture.web".to_owned(),
            query: b"via-ws".to_vec(),
        })
        .expect("ws through relay succeeds");
    assert_eq!(cap_ws.records[0].payload, b"via-ws");
    drop(ws_client);

    let bad_client = RemoteInspectionClient::connect(RemoteEndpoint::WebSocket(ws_url), InspectToken::generate());
    let deadline = Instant::now() + Duration::from_secs(3);
    while bad_client.status() != ConnectionStatus::Refused && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(bad_client.status(), ConnectionStatus::Refused);

    player_stop.store(true, std::sync::atomic::Ordering::Relaxed);
    let _ = player_thread.join();
    let _ = http_thread.join();
}

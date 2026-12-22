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
        resolve_request_path(&root, "/%2E%2E/secret"),
        Err(PathResolutionError::Forbidden)
    );
    assert_eq!(
        resolve_request_path(&root, "/..\\secret"),
        Err(PathResolutionError::BadRequest)
    );
}

#[test]
fn reports_browser_asset_content_types() {
    assert_eq!(content_type(Path::new("index.html")), "text/html; charset=utf-8");
    assert_eq!(content_type(Path::new("main.js")), "text/javascript; charset=utf-8");
    assert_eq!(content_type(Path::new("chunk.mjs")), "text/javascript; charset=utf-8");
    assert_eq!(content_type(Path::new("style.css")), "text/css; charset=utf-8");
    assert_eq!(content_type(Path::new("runtime.wasm")), "application/wasm");
    assert_eq!(
        content_type(Path::new("manifest.json")),
        "application/json; charset=utf-8"
    );
    assert_eq!(content_type(Path::new("icon.png")), "image/png");
    assert_eq!(content_type(Path::new("photo.jpg")), "image/jpeg");
    assert_eq!(content_type(Path::new("photo.jpeg")), "image/jpeg");
    assert_eq!(content_type(Path::new("anim.gif")), "image/gif");
    assert_eq!(content_type(Path::new("logo.svg")), "image/svg+xml");
    assert_eq!(content_type(Path::new("font.woff")), "font/woff");
    assert_eq!(content_type(Path::new("font.woff2")), "font/woff2");
    assert_eq!(content_type(Path::new("font.ttf")), "font/ttf");
    assert_eq!(content_type(Path::new("font.eot")), "application/vnd.ms-fontobject");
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
fn a_web_run_serves_until_it_is_cancelled() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("index.html"), "player").unwrap();
    let root = temp.path().canonicalize().unwrap();
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let cancellation = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let server = scope.spawn(|| serve(listener, &root, None, None, &cancellation));
        for _ in 0..2 {
            assert!(request(address, "GET / HTTP/1.1\r\nHost: localhost\r\n\r\n").ends_with("player"));
        }
        cancellation.store(true, std::sync::atomic::Ordering::Release);
        assert!(matches!(server.join().unwrap(), Err(RunError::Interrupted)));
    });
    assert!(TcpStream::connect(address).is_err());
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
    assert!(matches!(err, RunError::UnsupportedBrowserHostOs { os } if os == "unknown-os"));
}

fn request(address: std::net::SocketAddr, request: &str) -> String {
    let mut client = TcpStream::connect(address).unwrap();
    client.write_all(request.as_bytes()).unwrap();
    client.shutdown(std::net::Shutdown::Write).unwrap();
    let mut response = String::new();
    client.read_to_string(&mut response).unwrap();
    response
}

fn request_once(root: &Path, text: &str) -> String {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let root = root.to_path_buf();
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        serve_connection(stream, &root).unwrap();
    });

    let response = request(address, text);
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
        serve(
            http_listener,
            &root,
            Some(Duration::from_secs(4)),
            Some(&http_relay),
            &AtomicBool::new(false),
        )
        .unwrap();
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
    assert_eq!(
        relay.endpoint_announcement(),
        format!(
            "{} {} {}",
            acacia_inspection::ENDPOINT_LOG_PREFIX,
            tcp_addr,
            token.to_hex()
        )
    );
    assert_eq!(
        relay.player_query_suffix(),
        format!(
            "?inspect_ws=%2F__acacia%2Finspect%2Fplayer&inspect_token={}",
            token.to_hex()
        )
    );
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

#[test]
fn request_line_length_boundary_allows_8192_and_rejects_non_get_ws_upgrade() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("index.html"), "player").unwrap();
    let root = temp.path().canonicalize().unwrap();

    let exact_prefix = "GET /";
    let exact_suffix = " HTTP/1.1";
    let exact_len = 8192 - exact_prefix.len() - exact_suffix.len();
    let exact_req = format!(
        "{exact_prefix}{}{exact_suffix}\r\nHost: localhost\r\n\r\n",
        "a".repeat(exact_len)
    );
    let exact_resp = request_once(&root, &exact_req);
    assert!(exact_resp.starts_with("HTTP/1.1 404 Not Found\r\n"), "{exact_resp}");

    let long_req = format!(
        "{exact_prefix}{}{exact_suffix}\r\nHost: localhost\r\n\r\n",
        "a".repeat(exact_len + 1)
    );
    let long_resp = request_once(&root, &long_req);
    assert!(long_resp.starts_with("HTTP/1.1 414 URI Too Long\r\n"), "{long_resp}");

    let post_ws = request_once(
        &root,
        "POST /__acacia/inspect/player HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\n\r\n",
    );
    assert!(post_ws.starts_with("HTTP/1.1 405 Method Not Allowed\r\n"), "{post_ws}");
    assert_eq!(crate::run::web::find_header_end(b"GET / HTTP/1.1\n\nbody"), Some(16));
    assert_eq!(crate::run::web::find_header_end(b"GET / HTTP/1.1\n"), None);
}

#[test]
fn relay_push_worker_retains_live_workers_and_detects_slow_ws_handshake() {
    use std::io;
    use std::sync::atomic::AtomicBool;
    use std::sync::mpsc;

    use crate::run::web_relay::{ClientPeer, DetectedPrefix, detect_client_peer, detect_client_prefix};

    let relay = WebInspectRelay::bind(RunInspectConfig {
        listen_addr: "127.0.0.1:0".parse().unwrap(),
        token: acacia_inspection::InspectToken::generate(),
    })
    .unwrap();

    let (tx1, rx1) = mpsc::channel::<()>();
    let (tx2, rx2) = mpsc::channel::<()>();
    let h1 = std::thread::spawn(move || {
        let _ = rx1.recv();
    });
    let h2 = std::thread::spawn(move || {
        let _ = rx2.recv();
    });
    relay.push_worker(h1);
    relay.push_worker(h2);
    assert_eq!(relay.worker_count(), 3);
    drop(tx1);
    drop(tx2);
    relay.shutdown();
    assert_eq!(relay.worker_count(), 0);

    let stop = AtomicBool::new(false);
    let future = Instant::now() + Duration::from_secs(3);
    let expired = Instant::now() - Duration::from_secs(1);

    let mut would_block_calls = 0usize;
    let detected = detect_client_prefix(&stop, future, |buf| {
        would_block_calls += 1;
        if would_block_calls == 1 {
            Err(io::Error::from(io::ErrorKind::WouldBlock))
        } else {
            buf[..4].copy_from_slice(b"PING");
            Ok(4)
        }
    });
    assert_eq!(detected, Some(DetectedPrefix::Tcp));
    assert_eq!(would_block_calls, 2);
    assert_eq!(
        detect_client_prefix(&stop, expired, |_| Err(io::Error::from(io::ErrorKind::WouldBlock))),
        None
    );

    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let addr = listener.local_addr().unwrap();

    let mut partial_client = TcpStream::connect(addr).unwrap();
    let (partial_stream, _) = listener.accept().unwrap();
    partial_client.write_all(b"GE").unwrap();
    partial_client.flush().unwrap();
    partial_client.shutdown(std::net::Shutdown::Write).unwrap();
    let tcp_peer = detect_client_peer(partial_stream, &stop, expired);
    assert!(matches!(tcp_peer, Some(ClientPeer::Tcp { .. })));

    let mut ws_client = TcpStream::connect(addr).unwrap();
    let (ws_stream, _) = listener.accept().unwrap();
    ws_client
        .write_all(
            concat!(
                "GET / HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\n",
                "Connection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n",
                "Sec-WebSocket-Version: 13\r\n\r\n"
            )
            .as_bytes(),
        )
        .unwrap();
    ws_client.flush().unwrap();
    let ws_peer = detect_client_peer(ws_stream, &stop, future);
    assert!(matches!(ws_peer, Some(ClientPeer::WebSocket(_))));
}

#[test]
fn a_prefix_that_arrives_in_parts_is_read_whole_before_its_peer_is_chosen() {
    use std::sync::atomic::AtomicBool;

    use crate::run::web_relay::{DetectedPrefix, detect_client_prefix};

    let mut peeks = 0;
    let detected = detect_client_prefix(
        &AtomicBool::new(false),
        Instant::now() + Duration::from_secs(60),
        |buf| {
            peeks += 1;
            let arrived: &[u8] = if peeks == 1 { b"GE" } else { b"GET " };
            buf[..arrived.len()].copy_from_slice(arrived);
            Ok(arrived.len())
        },
    );
    assert_eq!(detected, Some(DetectedPrefix::WebSocket));
    assert_eq!(peeks, 2);
}

#[test]
fn the_relay_waits_out_the_handshake_before_it_takes_a_short_prefix_for_tcp() {
    use crate::run::web_relay::HANDSHAKE_TIMEOUT;

    let relay = WebInspectRelay::bind(RunInspectConfig {
        listen_addr: "127.0.0.1:0".parse().unwrap(),
        token: acacia_inspection::InspectToken::generate(),
    })
    .unwrap();
    let started = Instant::now();
    let mut client = TcpStream::connect(relay.local_addr()).unwrap();
    client.write_all(b"GE").unwrap();
    client.shutdown(std::net::Shutdown::Write).unwrap();

    // Taken for TCP, the two bytes are a cut frame, so the relay drops the
    // connection at the client's end of stream.
    let mut rest = Vec::new();
    client.read_to_end(&mut rest).unwrap();
    let waited = started.elapsed();
    relay.shutdown();
    assert!(rest.is_empty());
    assert!(
        waited >= HANDSHAKE_TIMEOUT,
        "the relay chose a peer after {waited:?}, before its {HANDSHAKE_TIMEOUT:?} handshake ended"
    );
}

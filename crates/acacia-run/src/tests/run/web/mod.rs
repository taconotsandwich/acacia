use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Instant;

use super::*;

/// How long a test waits on a socket before it fails.
const SOCKET_WAIT: Duration = Duration::from_secs(10);

#[test]
fn a_web_run_serves_until_it_is_cancelled() {
    #[cfg(unix)]
    let _guard = crate::run::tests::lock_script_spawn_test();
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("index.html"), "player").unwrap();
    let server = start_server(temp.path(), None, None).unwrap();
    let address = server.address();
    let cancellation = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let run = scope.spawn(|| serve(server, None, None, &cancellation));
        for _ in 0..2 {
            assert!(request(address, "GET / HTTP/1.1\r\nHost: localhost\r\n\r\n").ends_with("player"));
        }
        cancellation.store(true, std::sync::atomic::Ordering::Release);
        assert!(matches!(run.join().unwrap(), Err(RunError::Interrupted)));
    });
    assert!(TcpStream::connect(address).is_err());
}

#[test]
fn a_web_run_refuses_an_inspect_address_off_loopback_before_it_builds() {
    let project = tempfile::tempdir().unwrap();
    let listen_addr: std::net::SocketAddr = "0.0.0.0:0".parse().unwrap();
    let inspect = RunInspectConfig {
        listen_addr,
        token: acacia_inspection::InspectToken::generate(),
    };
    let result = run_web(
        project.path(),
        BuildProfile::Dev,
        None,
        None,
        false,
        Some(inspect),
        &Arc::default(),
    );

    assert!(
        matches!(result, Err(RunError::WebRelayNotLoopback { addr }) if addr == listen_addr),
        "{result:?}"
    );
    assert_eq!(fs::read_dir(project.path()).unwrap().count(), 0, "nothing was built");
}

#[test]
fn a_web_run_serves_on_the_port_it_was_given() {
    let temp = tempfile::tempdir().unwrap();
    let taken = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = taken.local_addr().unwrap().port();

    let error = start_server(temp.path(), Some(port), None).err().unwrap().to_string();
    assert!(
        error.starts_with(&format!("failed to bind the Web development server on port {port}: ")),
        "{error}"
    );
}

#[test]
fn the_relay_takes_only_its_own_websocket_paths() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("index.html"), "player").unwrap();
    let relay = WebInspectRelay::bind(RunInspectConfig {
        listen_addr: "127.0.0.1:0".parse().unwrap(),
        token: acacia_inspection::InspectToken::generate(),
    })
    .unwrap();
    let server = start_server(temp.path(), None, Some(&relay)).unwrap();
    let player_path = page_player_path(&relay);
    let other_secret = format!(
        "/__acacia/inspect/player/{}",
        acacia_inspection::InspectToken::generate().to_hex()
    );

    for (path, answer) in [
        (player_path.as_str(), "HTTP/1.1 101 "),
        ("/__acacia/inspect/player", "HTTP/1.1 404 "),
        ("/__acacia/inspect/player/", "HTTP/1.1 404 "),
        (other_secret.as_str(), "HTTP/1.1 404 "),
        ("/__acacia/inspect/client", "HTTP/1.1 101 "),
        ("/__acacia/inspect/other", "HTTP/1.1 404 "),
        ("/", "HTTP/1.1 200 "),
    ] {
        let response = request(
            server.address(),
            &format!(
                "GET {path} HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\n\
                 Connection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\
                 Sec-WebSocket-Version: 13\r\n\r\n"
            ),
        );
        assert!(response.starts_with(answer), "{path}: {response}");
    }
    relay.shutdown();
}

#[cfg(unix)]
#[test]
fn a_browser_that_stays_in_the_foreground_does_not_hold_up_a_web_run() {
    use crate::run::tests::{lock_script_spawn_test, wait_until, write_unix_script};

    for smoke in [None, Some(Duration::from_millis(300))] {
        let _guard = lock_script_spawn_test();
        let temp = tempfile::tempdir().unwrap();
        let path = |name: &str| temp.path().join(name);
        let script = "touch opened\nwhile [ ! -e closed ]; do sleep 0.02; done\ntouch outlived";
        let browser = write_unix_script(temp.path(), "browser.sh", script);
        let opener = PageOpener::start(std::process::Command::new(browser).current_dir(temp.path())).unwrap();
        wait_until(|| path("opened").exists());
        let server = start_server(temp.path(), None, None).unwrap();
        let address = server.address();

        let ended = serve(server, Some(opener), smoke, &AtomicBool::new(smoke.is_none()));

        assert!(TcpStream::connect(address).is_err());
        assert!(!path("outlived").exists());
        match smoke {
            Some(_) => ended.unwrap(),
            None => assert!(matches!(ended, Err(RunError::Interrupted))),
        }
        fs::write(path("closed"), "").unwrap();
        wait_until(|| path("outlived").exists());
    }
}

#[cfg(unix)]
#[test]
fn a_web_run_ends_when_its_page_cannot_be_opened() {
    let _guard = crate::run::tests::lock_script_spawn_test();
    let temp = tempfile::tempdir().unwrap();
    let browser = crate::run::tests::write_unix_script(temp.path(), "browser.sh", "exit 3");
    let opener = PageOpener::start(&mut std::process::Command::new(browser)).unwrap();
    let server = start_server(temp.path(), None, None).unwrap();
    let address = server.address();

    let error = serve(
        server,
        Some(opener),
        Some(Duration::from_secs(45)),
        &AtomicBool::new(false),
    )
    .unwrap_err();

    assert!(
        matches!(&error, RunError::BrowserNonZeroExit { status } if status.code() == Some(3)),
        "{error}"
    );
    assert!(TcpStream::connect(address).is_err());
}

/// The launch values the relay writes into the address of the player's page.
fn page_launch_values(relay: &WebInspectRelay) -> Vec<(String, String)> {
    relay
        .player_query_suffix()
        .strip_prefix('?')
        .unwrap()
        .split('&')
        .map(|parameter| parameter.split_once('=').unwrap())
        .map(|(name, value)| (name.to_owned(), value.replace("%2F", "/")))
        .collect()
}

/// The path at which the player's page connects to the relay.
fn page_player_path(relay: &WebInspectRelay) -> String {
    let values = page_launch_values(relay);
    assert_eq!(values[0].0, "inspect.connect");
    values[0].1.clone()
}

fn request(address: std::net::SocketAddr, request: &str) -> String {
    let mut client = TcpStream::connect(address).unwrap();
    client.set_read_timeout(Some(SOCKET_WAIT)).unwrap();
    client.write_all(request.as_bytes()).unwrap();
    client.shutdown(std::net::Shutdown::Write).unwrap();
    let mut response = String::new();
    client.read_to_string(&mut response).unwrap();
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
    let server = start_server(temp.path(), None, Some(&relay)).unwrap();
    let http_addr = server.address();
    let http_thread = std::thread::spawn(move || {
        serve(server, None, Some(Duration::from_secs(4)), &AtomicBool::new(false)).unwrap();
    });

    let player_path = page_player_path(&relay);
    let secret = player_path.strip_prefix("/__acacia/inspect/player/").unwrap();
    assert!(InspectToken::from_hex(secret).is_ok(), "{player_path}");
    assert_ne!(secret, token.to_hex());
    assert_eq!(
        page_launch_values(&relay),
        [
            ("inspect.connect".to_owned(), player_path.clone()),
            ("inspect.token".to_owned(), token.to_hex()),
        ]
    );

    // Simulated WASM player dialing outbound to the path its page names.
    let player_stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let player_stop_clone = Arc::clone(&player_stop);
    let player_token = token.clone();
    let session = PlaySessionId::fresh();
    let player_thread = std::thread::spawn(move || {
        let tcp = TcpStream::connect(http_addr).unwrap();
        tcp.set_read_timeout(Some(Duration::from_millis(20))).unwrap();
        let (mut ws, _) = tungstenite::client(format!("ws://{http_addr}{player_path}"), tcp).unwrap();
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
    client.set_read_timeout(Some(SOCKET_WAIT)).unwrap();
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

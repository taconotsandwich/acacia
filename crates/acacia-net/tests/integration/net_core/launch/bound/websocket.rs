use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;

use super::*;
use acacia_net::engine::websocket_transport;
use acacia_net::{NetworkListener, WebSocketServerSecurity};

/// Start a server with one WebSocket listener that serves `path` with
/// `security`, and return what it bound.
fn serve(app: &App, path: &str, security: WebSocketServerSecurity) -> NetworkEndpoint {
    let listener = NetworkListener::websocket(addr(0), path, security).unwrap();
    let session = app.world.resource::<NetSession>();
    session
        .start_server_with_options(
            NetworkServerOptions::new(vec![listener], authenticator()).unwrap(),
            START_TIMEOUT,
        )
        .expect("the server starts");
    session.bound_endpoints().remove(0)
}

/// The HTTP status that a browser page of `origin` gets for an upgrade.
fn upgrade_status(endpoint: &NetworkEndpoint, origin: &str) -> String {
    let mut stream = TcpStream::connect((endpoint.host(), endpoint.port())).expect("the listener accepts");
    stream.set_read_timeout(Some(START_TIMEOUT)).unwrap();
    write!(
        stream,
        "GET {} HTTP/1.1\r\nHost: {}:{}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\
         Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nOrigin: {origin}\r\n\r\n",
        endpoint.path(),
        endpoint.host(),
        endpoint.port(),
    )
    .expect("the request is sent");
    let mut status = [0; 12];
    stream.read_exact(&mut status).expect("the listener answers");
    String::from_utf8_lossy(&status[9..]).into_owned()
}

/// A server on `security` is bound to, and publishes, a `scheme` endpoint.
fn assert_scheme(security: WebSocketServerSecurity, scheme: &str) {
    let mut app = app_with_launch_values();
    let bound = serve(&app, "/play", security);
    assert_ne!(bound.port(), 0);
    assert_eq!(bound.to_string(), format!("{scheme}://127.0.0.1:{}/play", bound.port()));

    app.update();

    assert_eq!(published(&mut app), [("net.bound.ws".to_owned(), bound.to_string())]);
}

#[test]
fn a_listener_without_tls_of_its_own_is_bound_to_a_ws_endpoint() {
    assert_scheme(WebSocketServerSecurity::local_development(), "ws");
    assert_scheme(WebSocketServerSecurity::behind_tls_proxy(), "ws");
}

#[cfg(feature = "quic")]
#[test]
fn a_listener_that_terminates_tls_is_bound_to_a_wss_endpoint() {
    let identity = acacia_net::QuicLocalDevelopmentIdentity::generate("localhost").unwrap();
    let certificates = vec![identity.certificate_der().to_vec()];
    let security = WebSocketServerSecurity::tls(certificates, identity.private_key_der().to_vec()).unwrap();
    assert_scheme(security, "wss");
}

#[test]
fn a_websocket_server_started_with_one_transport_is_bound_too() {
    let mut app = app_with_launch_values();
    let transport = websocket_transport(
        "/play",
        WebSocketServerSecurity::local_development(),
        Vec::new(),
        Arc::new(authenticator()),
    )
    .unwrap();
    app.world
        .resource::<NetSession>()
        .start_server_with(addr(0), transport)
        .expect("the server starts");

    app.update();

    let bound = app.world.resource::<NetSession>().bound_endpoints();
    assert_eq!(bound.len(), 1);
    assert_eq!(published(&mut app), [("net.bound.ws".to_owned(), bound[0].to_string())]);
}

#[test]
fn a_value_that_cannot_be_published_leaves_the_server_running() {
    let mut app = app_with_launch_values();
    let bound = serve(&app, "/a\tb", WebSocketServerSecurity::local_development());
    assert_eq!(bound.path(), "/a\tb");

    app.update();

    assert!(published(&mut app).is_empty());
    assert!(app.world.resource::<LaunchValues>().get("net.bound.ws").is_none());
    assert_eq!(
        session_status(&app.world.resource::<NetSession>()).state,
        SessionState::Listening
    );
}

#[test]
fn every_websocket_listener_enforces_the_launch_origins() {
    let app = app();
    let session = app.world.resource::<NetSession>();
    let options = server_options(&[
        ("net.listen", "ws://127.0.0.1:0,ws://127.0.0.1:0/play"),
        ("net.ws.origins", "https://game.example, http://localhost:8080"),
    ])
    .unwrap();
    session
        .start_server_with_options(options, START_TIMEOUT)
        .expect("the server starts");

    let bound = session.bound_endpoints();
    assert_eq!(bound.len(), 2);
    for endpoint in &bound {
        assert_eq!(upgrade_status(endpoint, "https://game.example"), "101");
        assert_eq!(upgrade_status(endpoint, "http://localhost:8080"), "101");
        assert_eq!(upgrade_status(endpoint, "https://other.example"), "403");
    }
}

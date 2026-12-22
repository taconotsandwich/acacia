use super::*;
use acacia_net::{NetworkListener, WebSocketServerSecurity};

/// An address that only a listener with production security may bind.
const EVERY_ADDRESS: &str = "ws://0.0.0.0:0";

#[test]
fn listen_refuses_a_secure_endpoint_and_says_what_to_do() {
    for text in ["wss://127.0.0.1:0", "wss://s3cret:443/"] {
        let message = refusal(server_options(&[("net.listen", text)]));
        assert!(message.contains("`net.listen` takes no `wss://`"), "{message}");
        assert!(message.contains("listen on `ws://`"), "{message}");
        assert!(message.contains("with_websocket_security"), "{message}");
        assert!(!message.contains("s3cret"), "{message}");
    }
}

#[test]
fn listen_refuses_a_path_no_listener_serves() {
    let text = format!("ws://127.0.0.1:0/{}", "s3cret".repeat(400));
    let message = refusal(server_options(&[("net.listen", &text)]));
    assert!(message.contains("`net.listen` needs"), "{message}");
    assert!(!message.contains("s3cret"), "{message}");
}

#[test]
fn a_launch_listener_is_local_until_the_game_sets_its_security() {
    let options = || server_options(&[("net.listen", &format!("ws://127.0.0.1:0,{EVERY_ADDRESS}"))]).unwrap();
    let message = refusal(start(options()));
    assert!(message.contains("require a loopback address"), "{message}");

    start(options().with_websocket_security(WebSocketServerSecurity::behind_tls_proxy()))
        .expect("a proxied listener binds every address");
}

#[test]
fn the_security_replaces_the_one_a_listener_was_made_with() {
    let listener = NetworkListener::websocket(
        "0.0.0.0:0".parse().unwrap(),
        "/",
        WebSocketServerSecurity::behind_tls_proxy(),
    )
    .unwrap();
    let options = NetworkServerOptions::new(vec![listener], authenticator())
        .unwrap()
        .with_websocket_security(WebSocketServerSecurity::local_development());

    let message = refusal(start(options));
    assert!(message.contains("require a loopback address"), "{message}");
}

#[test]
fn origins_are_a_list_of_web_origins() {
    let options = |origins: &str| server_options(&[("net.listen", "ws://127.0.0.1:0"), ("net.ws.origins", origins)]);
    assert!(options("https://game.example, http://localhost:8080").is_ok());
    for origins in ["", "s3cret", "https://game.example,", "https://game.example,s3cret"] {
        let message = refusal(options(origins));
        assert!(
            message.contains("`net.ws.origins` needs at most 64"),
            "{origins:?}: {message}"
        );
        assert!(!message.contains("s3cret"), "{message}");
    }
}

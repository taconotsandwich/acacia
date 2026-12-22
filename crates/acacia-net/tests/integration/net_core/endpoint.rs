use acacia_net::{NetworkEndpoint, NetworkTransportKind};

fn parse(text: &str) -> NetworkEndpoint {
    text.parse()
        .unwrap_or_else(|error| panic!("{text:?} is an endpoint: {error}"))
}

#[test]
fn a_quic_endpoint_is_secure_and_has_no_path() {
    for text in ["quic://play.example:7777", " QUIC://play.example:7777/ "] {
        let endpoint = parse(text);
        assert_eq!(endpoint.transport(), NetworkTransportKind::Quic);
        assert_eq!(endpoint.host(), "play.example");
        assert_eq!(endpoint.port(), 7777);
        assert_eq!(endpoint.path(), "");
        assert!(endpoint.secure());
        assert_eq!(endpoint.to_string(), "quic://play.example:7777");
        assert_eq!(endpoint, NetworkEndpoint::quic("play.example", 7777).unwrap());
    }
}

#[test]
fn a_websocket_endpoint_keeps_its_path_and_security() {
    let plain = parse("ws://10.0.0.1:0");
    assert_eq!(plain.transport(), NetworkTransportKind::WebSocket);
    assert_eq!((plain.port(), plain.path(), plain.secure()), (0, "/", false));
    assert_eq!(plain.to_string(), "ws://10.0.0.1:0/");

    let secure = parse("wss://game_1.play-er.example:443/match/1");
    assert_eq!(secure.host(), "game_1.play-er.example");
    assert_eq!((secure.port(), secure.path(), secure.secure()), (443, "/match/1", true));
    assert_eq!(secure.to_string(), "wss://game_1.play-er.example:443/match/1");
}

#[test]
fn an_ipv6_host_is_bracketed_in_text_only() {
    for (text, written) in [
        ("quic://[::1]:7777", "quic://[::1]:7777"),
        ("ws://[2001:db8::7]:80/a", "ws://[2001:db8::7]:80/a"),
        ("wss://[::1]:443", "wss://[::1]:443/"),
    ] {
        let endpoint = parse(text);
        assert!(!endpoint.host().contains(['[', ']']), "{}", endpoint.host());
        assert_eq!(endpoint.to_string(), written);
        assert_eq!(parse(written), endpoint);
    }
    assert_eq!(
        NetworkEndpoint::quic("::1", 1).unwrap(),
        NetworkEndpoint::quic("[::1]", 1).unwrap()
    );
}

#[test]
fn a_constructor_normalizes_the_host_and_the_path_as_csharp_does() {
    let endpoint = |path| NetworkEndpoint::websocket(" play.example ", 80, path, false).unwrap();
    for (path, written) in [
        ("", "ws://play.example:80/"),
        (" / ", "ws://play.example:80/"),
        ("game", "ws://play.example:80/game"),
        (" /game ", "ws://play.example:80/game"),
    ] {
        assert_eq!(endpoint(path).to_string(), written);
    }
}

#[test]
fn a_constructor_refuses_what_has_no_text_form() {
    for host in [
        "",
        " ",
        "a b",
        "user@host",
        "host:1",
        "[host]",
        "[::1",
        "[127.0.0.1]",
        "a/b",
        "a?b",
        "a#b",
        "a,b",
    ] {
        assert!(NetworkEndpoint::quic(host, 1).is_err(), "QUIC host {host:?}");
        assert!(
            NetworkEndpoint::websocket(host, 1, "/", false).is_err(),
            "WebSocket host {host:?}"
        );
    }
    for path in ["/a?b", "/a#b", "/a\tb", "/a\nb"] {
        assert!(
            NetworkEndpoint::websocket("host", 1, path, false).is_err(),
            "path {path:?}"
        );
    }
}

#[test]
fn any_other_text_is_refused_without_repeating_it() {
    for text in [
        "",
        "s3cret",
        "s3cret:1",
        "://s3cret:1",
        "http://s3cret:1",
        "quic:s3cret:1",
        "quic://s3cret",
        "quic://s3cret:",
        "quic://:1",
        "quic://s3cret:+1",
        "quic://s3cret:-1",
        "quic://s3cret:65536",
        "quic:// s3cret:1",
        "quic://s3cret:1/path",
        "quic://s3cret:1?query",
        "quic://s3cret:1#fragment",
        "quic://user@s3cret:1",
        "quic://::1:1",
        "quic://[::1]",
        "quic://[s3cret]:1",
        "ws://user:s3cret@host:1/",
        "ws://s3cret:1/?query",
        "ws://s3cret:1/#fragment",
        "ws://s3cret/path",
        "wss://s3cret:1/a\tb",
    ] {
        let error = text
            .parse::<NetworkEndpoint>()
            .expect_err(&format!("{text:?} is no endpoint"));
        assert!(!error.to_string().contains("s3cret"), "{error}");
    }
}

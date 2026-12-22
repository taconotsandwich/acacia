use super::*;
use acacia_net::{
    JoinTicketIssuer, NetworkClientOptions, NetworkCredentials, NetworkEndpoint, QuicClientTrust,
    QuicLocalDevelopmentIdentity,
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use std::path::PathBuf;

const LISTEN: (&str, &str) = ("net.listen", "quic://127.0.0.1:0,quic://127.0.0.1:0");
const CONNECT: (&str, &str) = ("net.connect", "quic://localhost:7777");

fn credentials() -> NetworkCredentials {
    JoinTicketIssuer::new(signing_key(), AUDIENCE)
        .and_then(|issuer| issuer.issue([1; 16], Duration::from_secs(60), &[]))
        .expect("a join ticket")
        .create_credentials()
}

fn client_options(pairs: &[(&str, &str)]) -> Result<NetworkClientOptions, NetError> {
    NetworkClientOptions::from_launch(&launch_values(pairs), credentials())
}

/// The trust as its debug text, the only view of the policy it holds.
fn policy(trust: &QuicClientTrust) -> String {
    format!("{trust:?}")
}

/// The launch value `pin:<certificate>`.
fn pin(certificate: &[u8]) -> String {
    format!("pin:{}", URL_SAFE_NO_PAD.encode(certificate))
}

/// A file of this test process, removed when it drops.
struct TestFile(PathBuf);

impl TestFile {
    fn new(name: &str, content: &str) -> Self {
        let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("s3cret-{}-{name}", std::process::id()));
        std::fs::write(&path, content).expect("write the test file");
        Self(path)
    }

    fn path(&self) -> &str {
        self.0.to_str().expect("a UTF-8 path")
    }
}

impl Drop for TestFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[test]
fn a_server_without_an_identity_is_refused_and_told_both_ways_to_set_one() {
    let message = refusal(start(server_options(&[LISTEN]).unwrap()));
    assert!(message.contains("`net.quic.identity`"), "{message}");
    assert!(
        message.contains("`NetworkServerOptions::with_quic_identity`"),
        "{message}"
    );
}

#[test]
fn an_identity_set_in_code_reaches_every_quic_listener() {
    let identity = QuicLocalDevelopmentIdentity::generate("localhost").unwrap();
    let options = server_options(&[LISTEN])
        .unwrap()
        .with_quic_identity(identity.server_identity());
    start(options).expect("both listeners have an identity");
}

#[test]
fn a_development_identity_starts_every_quic_listener() {
    start(server_options(&[LISTEN, ("net.quic.identity", "dev")]).unwrap()).expect("both listeners have an identity");
}

#[test]
fn an_identity_is_read_from_pem_files() {
    let certified = rcgen::generate_simple_self_signed(["localhost".to_owned()]).unwrap();
    let certificate = TestFile::new("read-certificate", &certified.cert.pem());
    let key = TestFile::new("read-key", &certified.signing_key.serialize_pem());
    let identity = format!("{}, {}", certificate.path(), key.path());

    start(server_options(&[LISTEN, ("net.quic.identity", &identity)]).unwrap()).expect("the identity is complete");
}

#[test]
fn an_unusable_identity_is_refused_without_repeating_it() {
    let certified = rcgen::generate_simple_self_signed(["localhost".to_owned()]).unwrap();
    let certificate = TestFile::new("refused-certificate", &certified.cert.pem());
    let key = TestFile::new("refused-key", &certified.signing_key.serialize_pem());
    let broken = TestFile::new("refused-broken", "-----BEGIN s3cret\n");
    let (certificate, key, broken) = (certificate.path(), key.path(), broken.path());

    for (identity, problem) in [
        (String::new(), "needs `dev` or"),
        ("s3cret".to_owned(), "needs `dev` or"),
        (format!("{certificate},{key},{key}"), "needs `dev` or"),
        (format!("s3cret-missing,{key}"), "the certificate file cannot be read"),
        (format!("{certificate},s3cret-missing"), "the key file cannot be read"),
        (format!("{broken},{key}"), "the certificate file is not PEM"),
        (format!("{key},{key}"), "certificate chain is empty"),
        (
            format!("{certificate},{broken}"),
            "the key file holds no PEM private key",
        ),
        (
            format!("{certificate},{certificate}"),
            "the key file holds no PEM private key",
        ),
    ] {
        let message = refusal(server_options(&[LISTEN, ("net.quic.identity", &identity)]));
        assert!(message.contains("launch key `net.quic.identity`"), "{message}");
        assert!(message.contains(problem), "{message}");
        assert!(!message.contains("s3cret"), "{message}");
    }
}

#[cfg(feature = "websocket")]
#[test]
fn the_keys_of_a_transport_that_does_not_listen_are_not_read() {
    let websocket = ("net.listen", "ws://127.0.0.1:0");
    assert!(server_options(&[websocket, ("net.quic.identity", "s3cret")]).is_ok());
    assert!(server_options(&[LISTEN, ("net.ws.origins", "s3cret")]).is_ok());
}

#[test]
fn a_client_needs_the_connect_key() {
    let message = refusal(client_options(&[]));
    assert!(message.contains("`net.connect` is not set"), "{message}");
}

#[test]
fn connect_takes_one_quic_endpoint_with_a_port() {
    let options = client_options(&[("net.connect", "quic://[::1]:7777")]).unwrap();
    assert_eq!(options.endpoint, NetworkEndpoint::quic("::1", 7777).unwrap());
    assert_eq!(options.quic_trust.server_name(), "::1");

    for text in [
        "",
        "s3cret",
        "quic://s3cret:0",
        "quic://s3cret:1,quic://s3cret:2",
        "quic://-s3cret-:1",
    ] {
        let message = refusal(client_options(&[("net.connect", text)]));
        assert!(
            message.contains("`net.connect` needs one `quic://<host>:<port>` endpoint"),
            "{text:?}: {message}"
        );
        assert!(!message.contains("s3cret"), "{message}");
    }
}

#[test]
fn connect_refuses_a_websocket_endpoint_and_says_why() {
    for text in ["ws://s3cret:80/", "wss://s3cret:443/"] {
        let message = refusal(client_options(&[("net.connect", text)]));
        assert!(message.contains("`net.connect` takes no `ws://`"), "{message}");
        assert!(message.contains("Rust has no WebSocket client"), "{message}");
        assert!(!message.contains("s3cret"), "{message}");
    }
}

#[test]
fn trust_is_webpki_unless_a_certificate_is_pinned() {
    let webpki = policy(&QuicClientTrust::webpki("localhost").unwrap());
    assert_eq!(policy(&client_options(&[CONNECT]).unwrap().quic_trust), webpki);
    let named = client_options(&[CONNECT, ("net.quic.trust", "webpki")]).unwrap();
    assert_eq!(policy(&named.quic_trust), webpki);

    let identity = QuicLocalDevelopmentIdentity::generate("localhost").unwrap();
    let pinned = client_options(&[CONNECT, ("net.quic.trust", &pin(identity.certificate_der()))]).unwrap();
    assert_eq!(policy(&pinned.quic_trust), policy(&identity.client_trust()));
}

#[test]
fn any_other_trust_is_refused_without_repeating_it() {
    let identity = QuicLocalDevelopmentIdentity::generate("localhost").unwrap();
    let certificate = pin(identity.certificate_der());
    for text in [
        "",
        "s3cret",
        "pin:",
        "pin:s3cret!",
        &pin(b"s3cret"),
        &format!("{certificate}="),
        certificate.trim_start_matches("pin:"),
    ] {
        let message = refusal(client_options(&[CONNECT, ("net.quic.trust", text)]));
        assert!(
            message.contains("`net.quic.trust` needs `webpki` or `pin:<certificate>`"),
            "{message}"
        );
        assert!(!message.contains("s3cret"), "{message}");
    }
}

#[test]
fn a_client_start_refuses_an_endpoint_it_cannot_dial() {
    let app = app();
    let session = app.world.resource::<NetSession>();
    let start = |endpoint| {
        let options = client_options(&[CONNECT]).unwrap();
        session.start_client_with_options(NetworkClientOptions { endpoint, ..options })
    };

    let message = refusal(start(NetworkEndpoint::websocket("127.0.0.1", 80, "/", false).unwrap()));
    assert!(message.contains("there is no WebSocket client in Rust"), "{message}");

    let too_long = "s3cret".repeat(11);
    let message = refusal(start(NetworkEndpoint::quic(&too_long, 7777).unwrap()));
    assert!(message.contains("did not resolve"), "{message}");
    assert!(!message.contains("s3cret"), "{message}");
}

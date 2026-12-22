//! Sessions configured from launch values.

use super::support::*;
use acacia_net::core::join_ticket::IssuedJoinTicket;
use acacia_net::{
    JoinTicketAuthenticator, JoinTicketIssuer, JoinTicketSigningKey, JoinTicketValidationOptions, NetworkEndpoint,
    NetworkServerOptions,
};

mod bound;
#[cfg(feature = "quic")]
mod quic;
mod simulated_link;
#[cfg(feature = "websocket")]
mod websocket;

const AUDIENCE: &str = "launch-values";

#[cfg(feature = "quic")]
const LISTENER: &str = "quic://127.0.0.1:0";
#[cfg(not(feature = "quic"))]
const LISTENER: &str = "ws://127.0.0.1:0";

fn signing_key() -> JoinTicketSigningKey {
    JoinTicketSigningKey::from_bytes(1, &[7; 32]).expect("a signing key")
}

fn authenticator() -> JoinTicketAuthenticator {
    JoinTicketAuthenticator::new(signing_key(), JoinTicketValidationOptions::new(AUDIENCE)).expect("an authenticator")
}

/// A new join ticket, because the server redeems each one once.
fn ticket() -> IssuedJoinTicket {
    JoinTicketIssuer::new(signing_key(), AUDIENCE)
        .and_then(|issuer| issuer.issue([1; 16], Duration::from_secs(60), &[]))
        .expect("a join ticket")
}

fn server_options(pairs: &[(&str, &str)]) -> Result<NetworkServerOptions, NetError> {
    NetworkServerOptions::from_launch(&launch_values(pairs), authenticator())
}

fn options(listen: &str) -> NetworkServerOptions {
    server_options(&[("net.listen", listen), ("net.quic.identity", "dev")]).expect("the launch values are complete")
}

/// Start a server on `listen`, and return what it bound.
fn listen(app: &App, listen: &str) -> Vec<NetworkEndpoint> {
    let session = app.world.resource::<NetSession>();
    session
        .start_server_with_options(options(listen), START_TIMEOUT)
        .expect("the server starts");
    session.bound_endpoints()
}

/// The message of a refused configuration.
fn refusal<T>(result: Result<T, NetError>) -> String {
    match result.err().expect("the configuration is refused") {
        NetError::Transport(message) => message,
        other => panic!("unexpected error {other}"),
    }
}

fn app() -> App {
    let mut app = App::new();
    app.add_plugin(NetPlugin::new().same_thread());
    app
}

fn start(options: NetworkServerOptions) -> Result<(), NetError> {
    app()
        .world
        .resource::<NetSession>()
        .start_server_with_options(options, START_TIMEOUT)
}

#[test]
fn a_server_needs_the_listen_key() {
    let message = refusal(server_options(&[]));
    assert!(message.contains("`net.listen` is not set"), "{message}");
}

#[test]
fn listen_takes_one_to_eight_endpoints_with_an_ip_address() {
    for count in [1, 8] {
        assert!(server_options(&[("net.listen", &[LISTENER; 8][..count].join(","))]).is_ok());
    }
    let too_many = [LISTENER; 9].join(",");
    let scheme = LISTENER.split(':').next().unwrap();
    let named_host = format!("{scheme}://s3cret:1");
    let one_bad = format!("{LISTENER},s3cret");
    for text in ["", "s3cret", "http://s3cret:1", &named_host, &one_bad, &too_many] {
        let message = refusal(server_options(&[("net.listen", text)]));
        assert!(
            message.contains("`net.listen` needs 1 to 8 endpoints"),
            "{text:?}: {message}"
        );
        assert!(!message.contains("s3cret"), "{message}");
    }
}

#[cfg(not(all(feature = "quic", feature = "websocket")))]
#[test]
fn listen_refuses_a_transport_the_build_leaves_out() {
    let left_out = if cfg!(feature = "quic") {
        "ws://127.0.0.1:0"
    } else {
        "quic://127.0.0.1:0"
    };
    let message = refusal(server_options(&[("net.listen", left_out)]));
    assert!(message.contains("`net.listen`"), "{message}");
    assert!(message.contains("this build leaves out"), "{message}");
}

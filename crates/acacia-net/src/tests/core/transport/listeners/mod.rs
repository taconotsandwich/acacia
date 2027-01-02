use super::*;
use crate::NetworkTransportKind;
use crate::{JoinTicketAuthenticator, JoinTicketIssuer, JoinTicketSigningKey, JoinTicketValidationOptions};
use std::time::Duration;

#[test]
fn incomplete_listener_start_does_not_consume_join_tickets() {
    let key = JoinTicketSigningKey::from_bytes(7, &[9; 32]).unwrap();
    let issuer = JoinTicketIssuer::new(key.clone(), "listener-test").unwrap();
    let ticket = issuer
        .issue(uuid::Uuid::from_bytes([1; 16]), Duration::from_secs(60), &[])
        .unwrap();
    let admission = ListenerAdmission {
        active: AtomicBool::new(false),
        authenticator: Arc::new(
            JoinTicketAuthenticator::new(key, JoinTicketValidationOptions::new("listener-test")).unwrap(),
        ),
    };
    let address = "127.0.0.1:12345".parse().unwrap();
    assert!(matches!(
        admission.authorize(address, ticket.as_bytes()),
        AuthResult::Reject(_)
    ));
    admission.active.store(true, Ordering::Release);
    assert!(matches!(
        admission.authorize(address, ticket.as_bytes()),
        AuthResult::Accept(_)
    ));
    assert!(matches!(
        admission.authorize(address, ticket.as_bytes()),
        AuthResult::Reject(_)
    ));
}

#[test]
fn the_transport_kinds_have_the_numbers_of_the_c_abi() {
    assert_eq!(
        [
            NetworkTransportKind::Unspecified,
            NetworkTransportKind::Quic,
            NetworkTransportKind::WebSocket,
            NetworkTransportKind::MultipleListeners,
        ]
        .map(|kind| kind as u8),
        [0, 1, 2, 3]
    );
    assert_eq!(NetworkTransportKind::default(), NetworkTransportKind::Unspecified);
}

#[cfg(feature = "websocket")]
#[test]
fn a_listener_host_is_an_ip_address() {
    let listener =
        |host: &str| NetworkListener::websocket(host, 7777, "/", crate::WebSocketServerSecurity::behind_tls_proxy());
    for (host, address) in [
        ("127.0.0.1", "127.0.0.1:7777"),
        (" 0.0.0.0 ", "0.0.0.0:7777"),
        ("::1", "[::1]:7777"),
        ("[::]", "[::]:7777"),
    ] {
        assert_eq!(listener(host).unwrap().address(), address.parse().unwrap(), "{host:?}");
    }
    for host in ["", "localhost", "game.example", "*", "[127.0.0.1]", "127.0.0.1:80"] {
        let refused = listener(host).err().expect("the host is refused").to_string();
        assert!(
            refused.contains("a listener host is an IP address"),
            "{host:?}: {refused}"
        );
    }
}

#[cfg(feature = "quic")]
#[test]
fn a_quic_listener_takes_the_same_hosts() {
    let identity = crate::QuicLocalDevelopmentIdentity::generate("localhost").unwrap();
    let listener = |host: &str| NetworkListener::quic(host, 7777, identity.server_identity());
    assert_eq!(listener("[::1]").unwrap().address(), "[::1]:7777".parse().unwrap());
    assert!(listener("localhost").is_err());
}

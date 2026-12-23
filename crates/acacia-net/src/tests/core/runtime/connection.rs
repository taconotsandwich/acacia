use super::*;
use crate::core::transport::loopback::LoopbackFabric;
use crate::core::transport::{EndpointFactory, EndpointMode, TransportChoice};

const ADDRESS: &str = "127.0.0.1:0";

/// The kind of a server that opened `choice`.
fn kind_of(choice: TransportChoice) -> Option<NetworkTransportKind> {
    let transport = EndpointFactory::new(Some(choice), None)
        .open(EndpointMode::Server, ADDRESS.parse().unwrap())
        .expect("the endpoint opens");
    transport_kind(&transport)
}

#[test]
fn a_transport_in_memory_has_no_kind() {
    let choice = TransportChoice::Loopback {
        fabric: LoopbackFabric::new(),
        local: ADDRESS.parse().unwrap(),
    };
    assert_eq!(kind_of(choice), None);
}

#[cfg(any(feature = "quic", feature = "websocket"))]
mod listening {
    use super::*;
    use crate::core::join_ticket::{JoinTicketAuthenticator, JoinTicketSigningKey, JoinTicketValidationOptions};
    use crate::core::transport::listeners::{NetworkListener, NetworkServerOptions};

    fn kind_of_listeners(listeners: Vec<NetworkListener>) -> Option<NetworkTransportKind> {
        let key = JoinTicketSigningKey::from_bytes(1, &[7; 32]).unwrap();
        let authenticator =
            JoinTicketAuthenticator::new(key, JoinTicketValidationOptions::new("transport-kind")).unwrap();
        kind_of(TransportChoice::Listeners(
            NetworkServerOptions::new(listeners, authenticator).unwrap(),
        ))
    }

    #[cfg(feature = "quic")]
    fn quic() -> NetworkListener {
        let identity = crate::QuicLocalDevelopmentIdentity::generate("localhost").unwrap();
        NetworkListener::quic(ADDRESS.parse().unwrap(), identity.server_identity())
    }

    #[cfg(feature = "websocket")]
    fn websocket() -> NetworkListener {
        let security = crate::WebSocketServerSecurity::local_development();
        NetworkListener::websocket(ADDRESS.parse().unwrap(), "/", security).unwrap()
    }

    #[cfg(feature = "quic")]
    #[test]
    fn listeners_for_quic_alone_take_quic_connections() {
        for listeners in [vec![quic()], vec![quic(), quic()]] {
            assert_eq!(kind_of_listeners(listeners), Some(NetworkTransportKind::Quic));
        }
    }

    #[cfg(feature = "websocket")]
    #[test]
    fn listeners_for_websockets_alone_take_websocket_connections() {
        for listeners in [vec![websocket()], vec![websocket(), websocket()]] {
            assert_eq!(kind_of_listeners(listeners), Some(NetworkTransportKind::WebSocket));
        }
    }

    #[cfg(all(feature = "quic", feature = "websocket"))]
    #[test]
    fn listeners_for_both_do_not_tell_what_a_connection_speaks() {
        for listeners in [vec![quic(), websocket()], vec![websocket(), quic()]] {
            assert_eq!(kind_of_listeners(listeners), None);
        }
    }
}

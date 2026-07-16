
use super::*;

use crate::core::auth::{ClientData, RejectReason};
use crate::core::join_ticket::JoinTicketIdentity;
use crate::core::transport::{ActiveTransport, EndpointFactory, EndpointMode, TransportChoice};

use std::time::{Duration, Instant};

const TEST_TOKEN: [u8; crate::core::join_ticket::MIN_JOIN_TICKET_BYTES] =
    [0xA5; crate::core::join_ticket::MIN_JOIN_TICKET_BYTES];

struct ExactTokenAuthenticator;

struct SaturatingAuthenticator {
    invocations: Arc<AtomicUsize>,
    entered: mpsc::Sender<()>,
    release: Mutex<mpsc::Receiver<()>>,
}

fn expected_client_data() -> ClientData {
    ClientData {
        join_ticket: Some(JoinTicketIdentity {
            nonce: [0x11; 16],
            subject: [0x22; 16],
            issued_at: 100,
            expires_at: 200,
            claims: vec![1, 2, 3, 4],
        }),
    }
}

impl AuthHandler for ExactTokenAuthenticator {
    fn authorize(&self, _addr: SocketAddr, token: &[u8]) -> AuthResult {
        if token == TEST_TOKEN {
            AuthResult::Accept(expected_client_data())
        } else {
            AuthResult::Reject(RejectReason::new("invalid test credential"))
        }
    }
}

impl AuthHandler for SaturatingAuthenticator {
    fn authorize(&self, _addr: SocketAddr, _token: &[u8]) -> AuthResult {
        self.invocations.fetch_add(1, Ordering::Relaxed);
        let _ = self.entered.send(());
        let _ = self
            .release
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .recv();
        AuthResult::Reject(RejectReason::new("saturated verifier released"))
    }
}

fn test_authenticator() -> Arc<dyn AuthHandler> {
    Arc::new(ExactTokenAuthenticator)
}

fn test_credentials() -> NetworkCredentials {
    NetworkCredentials::join_ticket(TEST_TOKEN.to_vec()).expect("test credentials")
}

fn invalid_test_credentials() -> NetworkCredentials {
    NetworkCredentials::join_ticket(vec![0xA6; TEST_TOKEN.len()])
        .expect("invalid test credentials still have a bounded envelope")
}

fn local_client(trust: &QuicClientTrust) -> QuicTransport {
    QuicTransport::client_with_trust_and_credentials(trust, test_credentials())
        .expect("authenticated client")
}

fn raw_tls_connection(
    address: SocketAddr,
    trust: &QuicClientTrust,
) -> (Runtime, Endpoint, quinn::Connection) {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .expect("raw client runtime");
    let bind_ip = if address.is_ipv4() {
        IpAddr::V4(Ipv4Addr::UNSPECIFIED)
    } else {
        IpAddr::V6(Ipv6Addr::UNSPECIFIED)
    };
    let mut endpoint = {
        let _guard = runtime.enter();
        Endpoint::client(SocketAddr::new(bind_ip, 0)).expect("raw client endpoint")
    };
    endpoint.set_default_client_config(
        make_client_config_with_trust(trust).expect("raw client TLS config"),
    );
    let connection = runtime.block_on(async {
        endpoint
            .connect(address, trust.server_name())
            .expect("raw client connect issue")
            .await
            .expect("raw client TLS handshake")
    });
    (runtime, endpoint, connection)
}

fn poll_events(transport: &mut QuicTransport) -> Vec<TransportEvent<QuicConnId>> {
    let mut events = Vec::new();
    transport.poll(&mut TransportContext::new(&mut events, Duration::ZERO));
    events
}

fn run_handshake(mut server: QuicTransport, mut client: QuicTransport) -> bool {
    let server_addr = server.local_addr().expect("server local address");
    client.connect(server_addr).expect("connect issue");
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        let mut client_events = Vec::new();
        client.poll(&mut TransportContext::new(
            &mut client_events,
            Duration::ZERO,
        ));
        for event in client_events {
            match event {
                TransportEvent::Connected { .. } => return true,
                TransportEvent::Disconnected { .. } => return false,
                TransportEvent::Received { .. } => {}
            }
        }
        let mut server_events = Vec::new();
        server.poll(&mut TransportContext::new(
            &mut server_events,
            Duration::ZERO,
        ));
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("QUIC handshake did not resolve before deadline");
}

fn local_server(identity: &QuicServerIdentity) -> QuicTransport {
    QuicTransport::listen_with_identity_and_auth(
        "127.0.0.1:0".parse().unwrap(),
        identity,
        test_authenticator(),
    )
    .expect("listen")
}

fn open_factory_client(factory: &mut EndpointFactory, peer: SocketAddr) -> QuicTransport {
    match factory
        .open(EndpointMode::Client, peer)
        .expect("open client endpoint")
    {
        ActiveTransport::Quic(transport) => transport,
        ActiveTransport::Loopback(_) | ActiveTransport::FaultyLoopback(_) => {
            panic!("expected QUIC transport")
        }
    }
}

fn local_server_with_limits(
    identity: &QuicServerIdentity,
    limits: ServerAdmissionLimits,
) -> QuicTransport {
    QuicTransport::listen_with_config_and_limits(
        "127.0.0.1:0".parse().unwrap(),
        make_server_config(identity).expect("server config"),
        test_authenticator(),
        limits,
    )
    .expect("listen")
}

mod auth;
mod connections;

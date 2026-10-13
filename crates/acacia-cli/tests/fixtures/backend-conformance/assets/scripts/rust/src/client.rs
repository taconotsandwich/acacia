use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use acacia_net::{
    core::transport::{
        quic::{QuicClientTrust, QuicEndpointConfig},
        TransportConfig,
    },
    ChannelKind, ConnectionId, NetInbox, NetworkCredentials, NetworkSession, Sender, SessionRole,
};
use base64::{
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
    Engine,
};
use serde::Deserialize;

use super::messages::{ConformancePing, ConformancePong};

const SEQUENCE: u32 = 0xFACADE01;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct TicketResponse {
    ticket: String,
    pinned_certificate: String,
}

#[derive(Clone)]
pub struct ClientProbe {
    pongs: Arc<NetInbox<ConformancePong>>,
    pings: Sender<ConformancePing>,
    connection: ConnectionId,
    nonce: u64,
    started: Instant,
    sent: bool,
    complete: bool,
    authenticated: bool,
    hold: Duration,
}

impl ClientProbe {
    pub fn start(session: &NetworkSession) -> Self {
        let nonce: u64 = std::env::var("ACACIA_CONFORMANCE_CLIENT_NONCE")
            .expect("configured nonce")
            .parse()
            .expect("unsigned nonce");
        let base = std::env::var("ACACIA_CONFORMANCE_HTTP_BASE").expect("ticket service URL");
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(5)))
            .build()
            .new_agent();
        let response = agent
            .post(format!("{base}/ticket"))
            .header("Content-Type", "application/json")
            .send(format!("{{\"ClientNonce\":{nonce}}}"))
            .expect("request join ticket")
            .body_mut()
            .read_to_string()
            .expect("join ticket response");
        let ticket: TicketResponse = serde_json::from_str(&response).expect("ticket response JSON");
        let credentials = NetworkCredentials::join_ticket(
            URL_SAFE_NO_PAD
                .decode(ticket.ticket)
                .expect("join ticket encoding"),
        )
        .expect("join ticket credentials");
        let trust = QuicClientTrust::pinned_certificate(
            "localhost",
            STANDARD
                .decode(ticket.pinned_certificate)
                .expect("certificate encoding"),
        )
        .expect("pinned server certificate");
        let pongs = Arc::new(
            session
                .open_recv(ChannelKind::ReliableOrdered)
                .expect("pong inbox"),
        );
        let pings = session
            .open_sender(ChannelKind::ReliableOrdered)
            .expect("ping sender");
        let port: u16 = std::env::var("ACACIA_CONFORMANCE_NETWORK_PORT")
            .expect("server port")
            .parse()
            .expect("valid port");
        let connection = session
            .start_client_with(
                ([127, 0, 0, 1], port).into(),
                TransportConfig::Quic(QuicEndpointConfig::client_authenticated(trust, credentials)),
            )
            .expect("start native runtime client");
        Self {
            pongs,
            pings,
            connection,
            nonce,
            started: Instant::now(),
            sent: false,
            complete: false,
            authenticated: false,
            hold: {
                let millis: u64 = std::env::var("ACACIA_CONFORMANCE_CLIENT_HOLD_MS")
                    .unwrap_or_else(|_| "0".into())
                    .parse()
                    .expect("client hold milliseconds");
                assert!(
                    millis <= 90_000,
                    "client hold must be at most 90000 milliseconds"
                );
                Duration::from_millis(millis)
            },
        }
    }

    pub fn update(&mut self, session: &NetworkSession) -> bool {
        if self.complete {
            return true;
        }
        assert!(
            self.started.elapsed() < self.hold + Duration::from_secs(15),
            "native client timed out"
        );
        if !self.sent
            && session.authoritative_client_id().is_some()
            && session.connections().contains(&self.connection)
        {
            assert_eq!(session.status().role, SessionRole::Client);
            self.pings
                .send(
                    self.connection,
                    ConformancePing {
                        client_nonce: self.nonce,
                        sequence: SEQUENCE,
                    },
                )
                .expect("send native runtime ping");
            self.sent = true;
        }
        for incoming in self.pongs.drain() {
            assert_eq!(incoming.from, self.connection);
            assert_eq!(incoming.message.client_nonce, self.nonce);
            assert_eq!(incoming.message.sequence, SEQUENCE);
            assert_eq!(incoming.message.authenticated, 1);
            self.authenticated = true;
        }
        if self.authenticated {
            assert!(
                session.connections().contains(&self.connection),
                "QUIC client disconnected during gameplay"
            );
        }
        if self.authenticated && self.started.elapsed() >= self.hold {
            session
                .stop_and_wait(Duration::from_secs(5))
                .expect("stop native client");
            println!("ACACIA_BACKEND_CONFORMANCE_RUNTIME_CLIENT {{\"Succeeded\":true,\"Language\":\"rust\"}}");
            self.complete = true;
        }
        self.complete
    }
}

use std::sync::Arc;

use acacia_net::{ChannelKind, NetInbox, NetMessage, NetworkSession, Sender};
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize, NetMessage)]
#[net_message(namespace = "BackendConformance")]
pub struct ConformancePing {
    pub client_nonce: u64,
    pub sequence: u32,
}

#[derive(Clone, Serialize, Deserialize, NetMessage)]
#[net_message(namespace = "BackendConformance")]
pub struct ConformancePong {
    pub client_nonce: u64,
    pub sequence: u32,
    pub authenticated: u8,
}

#[derive(Clone)]
pub struct Messages {
    pings: Arc<NetInbox<ConformancePing>>,
    pongs: Sender<ConformancePong>,
}

impl Messages {
    pub fn new(session: &NetworkSession) -> Self {
        Self {
            pings: Arc::new(
                session
                    .open_recv(ChannelKind::ReliableOrdered)
                    .expect("ping receiver"),
            ),
            pongs: session
                .open_sender(ChannelKind::ReliableOrdered)
                .expect("pong sender"),
        }
    }

    pub fn update(&self, session: &NetworkSession) {
        for incoming in self.pings.drain() {
            let ping = incoming.message;
            let authenticated = session
                .authenticated_identity(incoming.from)
                .and_then(|data| data.join_ticket)
                .is_some_and(|ticket| ticket.claims == ping.client_nonce.to_le_bytes());
            self.pongs
                .send(
                    incoming.from,
                    ConformancePong {
                        client_nonce: ping.client_nonce,
                        sequence: ping.sequence,
                        authenticated: u8::from(authenticated),
                    },
                )
                .expect("send authenticated pong");
        }
    }
}

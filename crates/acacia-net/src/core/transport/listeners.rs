use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

use crate::core::auth::{AuthResult, RejectReason};

use super::*;

pub const MAX_SERVER_LISTENERS: usize = 8;

#[derive(Clone)]
pub enum ServerListener {
    #[cfg(feature = "quic")]
    Quic {
        address: SocketAddr,
        identity: quic::QuicServerIdentity,
    },
    #[cfg(feature = "websocket")]
    WebSocket {
        address: SocketAddr,
        config: websocket::WebSocketServerConfig,
    },
}

#[derive(Clone)]
pub struct ServerListeners {
    listeners: Vec<ServerListener>,
    authenticator: Arc<dyn AuthHandler>,
}

impl ServerListeners {
    pub fn new(
        listeners: Vec<ServerListener>,
        authenticator: Arc<dyn AuthHandler>,
    ) -> Result<Self, TransportError> {
        if listeners.is_empty() || listeners.len() > MAX_SERVER_LISTENERS {
            return Err(TransportError::Other(
                "a server requires 1 to 8 listeners".into(),
            ));
        }
        Ok(Self {
            listeners,
            authenticator,
        })
    }

    pub(crate) fn primary_address(&self) -> SocketAddr {
        match &self.listeners[0] {
            #[cfg(feature = "quic")]
            ServerListener::Quic { address, .. } => *address,
            #[cfg(feature = "websocket")]
            ServerListener::WebSocket { address, .. } => *address,
        }
    }

    pub(crate) fn open(&self) -> Result<ListenerTransport, TransportError> {
        let admission = Arc::new(ListenerAdmission {
            active: AtomicBool::new(false),
            authenticator: self.authenticator.clone(),
        });
        let mut transports = Vec::with_capacity(self.listeners.len());
        for listener in &self.listeners {
            let (address, config) = match listener {
                #[cfg(feature = "quic")]
                ServerListener::Quic { address, identity } => (
                    *address,
                    TransportConfig::quic_server_authenticated(identity.clone(), admission.clone()),
                ),
                #[cfg(feature = "websocket")]
                ServerListener::WebSocket { address, config } => (
                    *address,
                    TransportConfig::WebSocket {
                        config: config.clone(),
                        authenticator: admission.clone(),
                    },
                ),
            };
            // A failed bind drops every endpoint already opened in this batch.
            let mut factory = EndpointFactory::new(Some(config.into()), None);
            transports.push(factory.open(EndpointMode::Server, address)?);
        }
        admission.active.store(true, Ordering::Release);
        Ok(ListenerTransport {
            transports,
            routes: HashMap::new(),
            retired: Vec::new(),
        })
    }
}

struct ListenerAdmission {
    active: AtomicBool,
    authenticator: Arc<dyn AuthHandler>,
}

impl AuthHandler for ListenerAdmission {
    fn authorize(&self, address: SocketAddr, token: &[u8]) -> AuthResult {
        if !self.active.load(Ordering::Acquire) {
            return AuthResult::Reject(RejectReason::new("server listeners are not ready"));
        }
        self.authenticator.authorize(address, token)
    }
}

pub(crate) struct ListenerTransport {
    transports: Vec<ActiveTransport>,
    routes: HashMap<u64, usize>,
    retired: Vec<u64>,
}

impl ListenerTransport {
    pub(crate) fn poll(&mut self, context: &mut TransportContext<u64>) {
        for conn in self.retired.drain(..) {
            self.routes.remove(&conn);
        }
        let timeout = context.timeout / self.transports.len() as u32;
        for (index, transport) in self.transports.iter_mut().enumerate() {
            let start = context.events.len();
            transport.poll(&mut TransportContext::new(context.events, timeout));
            for event in &context.events[start..] {
                match event {
                    TransportEvent::Connected { conn, .. } => {
                        self.routes.insert(*conn, index);
                    }
                    TransportEvent::Disconnected { conn, .. } => self.retired.push(*conn),
                    TransportEvent::Received { .. } => {}
                }
            }
        }
    }

    pub(crate) fn send(
        &mut self,
        conn: u64,
        channel: ChannelKind,
        payload: Bytes,
    ) -> Result<(), TransportError> {
        let transport = self
            .routes
            .get(&conn)
            .ok_or_else(|| TransportError::UnknownConnection(conn.to_string()))?;
        self.transports[*transport].send(conn, channel, payload)
    }

    pub(crate) fn disconnect(&mut self, conn: u64) {
        if let Some(index) = self.routes.get(&conn) {
            self.transports[*index].disconnect(conn);
        }
    }

    pub(crate) fn take_client_data(&mut self, conn: u64) -> Option<ClientData> {
        self.transports[*self.routes.get(&conn)?].take_client_data(conn)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        JoinTicketAuthenticator, JoinTicketIssuer, JoinTicketSigningKey,
        JoinTicketValidationOptions,
    };
    use std::time::Duration;

    #[test]
    fn incomplete_listener_start_does_not_consume_join_tickets() {
        let key = JoinTicketSigningKey::from_bytes(7, &[9; 32]).unwrap();
        let issuer = JoinTicketIssuer::new(key.clone(), "listener-test").unwrap();
        let ticket = issuer.issue([1; 16], Duration::from_secs(60), &[]).unwrap();
        let admission = ListenerAdmission {
            active: AtomicBool::new(false),
            authenticator: Arc::new(
                JoinTicketAuthenticator::new(
                    key,
                    JoinTicketValidationOptions::new(b"listener-test".to_vec()),
                )
                .unwrap(),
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
}

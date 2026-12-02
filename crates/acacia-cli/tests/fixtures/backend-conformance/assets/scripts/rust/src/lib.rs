use std::{io::Read, net::SocketAddr, sync::Arc, time::Duration};

use acacia_http_server::{ExecutionKind, HttpResponse, HttpServer, HttpServerConfig, Method, StatusCode};
use acacia_net::{
    core::transport::{
        listeners::{ServerListener, ServerListeners},
        quic::QuicLocalDevelopmentIdentity,
        websocket::WebSocketServerConfig,
    },
    JoinTicketAuthenticator, JoinTicketSigningKey, JoinTicketValidationOptions, NetworkSession,
    SessionRole,
};
use acacia_script_rs::{script, ScriptCtx, Start, Update};

#[cfg(feature = "gameplay")]
mod gameplay;

mod tickets;
use tickets::{Tickets, AUDIENCE};
mod messages;
use messages::Messages;
mod client;
use client::ClientProbe;

#[script]
#[derive(Clone, Default)]
struct NativeServerProbe {
    #[field]
    start_server: bool,
    #[field]
    start_client: bool,
    ticks: u32,
    #[cfg(feature = "gameplay")]
    gameplay: gameplay::Gameplay,
    tickets: Option<Tickets>,
    messages: Option<Messages>,
    client: Option<ClientProbe>,
}

impl Start for NativeServerProbe {
    fn start(&mut self, cx: &mut ScriptCtx) {
        if self.start_client
            && std::env::var("ACACIA_CONFORMANCE_ROLE").as_deref() == Ok("runtime-native-client")
        {
            let session = cx.resource::<NetworkSession>().expect("networking package");
            self.client = Some(ClientProbe::start(&session));
            return;
        }
        if !self.start_server {
            return;
        }
        let mut secret = [0; 32];
        std::fs::File::open("/dev/urandom")
            .and_then(|mut source| source.read_exact(&mut secret))
            .expect("operating system ticket key entropy");
        let key = JoinTicketSigningKey::from_bytes(1, &secret).expect("ticket key");
        secret.fill(0);
        let auth = JoinTicketAuthenticator::new(
            key.clone(),
            JoinTicketValidationOptions::new(AUDIENCE.as_bytes().to_vec()),
        )
        .expect("ticket authenticator");
        let identity =
            QuicLocalDevelopmentIdentity::generate("localhost").expect("test TLS identity");
        self.tickets = Some(Tickets::new(key, identity.certificate_der()));
        let address = service_address(
            "ACACIA_CONFORMANCE_GAME_HOST",
            "ACACIA_CONFORMANCE_NETWORK_PORT",
        );
        let websocket = WebSocketServerConfig::tls(
            "/acacia",
            vec![identity.certificate_der().to_vec()],
            identity.private_key_der().to_vec(),
        )
        .expect("WebSocket TLS identity")
        .with_allowed_origins(
            std::env::var("ACACIA_CONFORMANCE_BROWSER_ORIGINS")
                .unwrap_or_default()
                .split(',')
                .filter(|origin| !origin.is_empty())
                .map(str::to_owned)
                .collect(),
        )
        .expect("browser origin allowlist");
        let listeners = ServerListeners::new(
            vec![
                ServerListener::Quic {
                    address,
                    identity: identity.server_identity(),
                },
                ServerListener::WebSocket {
                    address,
                    config: websocket,
                },
            ],
            Arc::new(auth),
        )
        .expect("shared server listeners");
        let session = cx.resource::<NetworkSession>().expect("networking package");
        self.messages = Some(Messages::new(&session));
        session
            .start_server_listeners(listeners, Duration::from_secs(5))
            .expect("server listeners");
        let http = cx
            .resource::<HttpServer>()
            .expect("Rust HTTP server resource");
        http.register_route(Method::POST, "/control/ready", ExecutionKind::World)
            .expect("ready route");
        http.register_route(Method::GET, "/native-state", ExecutionKind::World)
            .expect("state route");
        http.register_route(Method::OPTIONS, "/ticket", ExecutionKind::World)
            .expect("ticket preflight route");
        http.register_route(Method::POST, "/ticket", ExecutionKind::World)
            .expect("ticket route");
        http.start(HttpServerConfig {
            bind_addr: service_address(
                "ACACIA_CONFORMANCE_HTTP_HOST",
                "ACACIA_CONFORMANCE_HTTP_PORT",
            ),
            ..HttpServerConfig::default()
        })
        .expect("HTTP listener");
        http.set_ready(false).expect("close admission");
    }
}

impl Update for NativeServerProbe {
    fn update(&mut self, cx: &mut ScriptCtx) {
        if let Some(client) = &mut self.client {
            let session = cx.resource::<NetworkSession>().expect("networking package");
            if client.update(&session) {
                cx.resource::<acacia_app::AppExit>()
                    .expect("application exit resource")
                    .request();
            }
            return;
        }
        let role = cx
            .resource::<NetworkSession>()
            .expect("networking package")
            .status()
            .role;
        if !matches!(role, SessionRole::Server | SessionRole::Host) {
            return;
        }
        self.ticks = self.ticks.saturating_add(1);
        if self.ticks == 1 {
            println!("ACACIA_SCRIPT_PROBE rust tick=1");
        }
        if !self.start_server {
            return;
        }
        #[cfg(feature = "gameplay")]
        self.gameplay.update(cx);
        self.messages
            .as_ref()
            .expect("message service")
            .update(&cx.resource::<NetworkSession>().expect("networking package"));
        let http = cx.resource::<HttpServer>().expect("HTTP package");
        for _ in 0..64 {
            let Some(request) = http.try_next_request().expect("HTTP request") else {
                break;
            };
            let response = match request.path() {
                "/ticket" if request.method == Method::OPTIONS => {
                    HttpResponse::new(StatusCode::NO_CONTENT, "")
                }
                "/ticket" => self
                    .tickets
                    .as_ref()
                    .expect("ticket service")
                    .issue(&request.body),
                "/control/ready" => {
                    http.set_ready(true).expect("open admission");
                    HttpResponse::new(StatusCode::ACCEPTED, "")
                }
                "/native-state" => {
                    HttpResponse::json(StatusCode::OK, format!("{{\"ticks\":{}}}", self.ticks))
                }
                _ => HttpResponse::new(StatusCode::NOT_FOUND, ""),
            };
            let response = if request.path() == "/ticket" {
                tickets::with_cors(response, &request)
            } else {
                response
            };
            let _ = http.complete(request.generation, request.request_id, response);
        }
    }
}

fn service_address(host: &str, port: &str) -> SocketAddr {
    let host = std::env::var(host).unwrap_or_else(|_| "127.0.0.1".to_owned());
    let port = std::env::var(port).expect("configured service port");
    format!("{host}:{port}").parse().expect("service address")
}

use std::{io::Read, time::Duration};

use acacia::app::LaunchValues;
use acacia::http::{ExecutionKind, HttpResponse, HttpServer, HttpServerOptions, Method, StatusCode};
use acacia::networking::{
    JoinTicketAuthenticator, JoinTicketSigningKey, JoinTicketValidationOptions, NetSession,
    NetworkServerOptions, QuicLocalDevelopmentIdentity, WebSocketServerSecurity,
};
use acacia::script::{script, ScriptCtx, Start, Update};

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
        let values = cx.resource::<LaunchValues>().expect("launch values");
        if self.start_client && values.get("conformance.role") == Some("runtime-native-client") {
            let session = cx.resource::<NetSession>().expect("networking package");
            self.client = Some(ClientProbe::start(&session, &values));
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
        let security = WebSocketServerSecurity::tls(
            vec![identity.certificate_der().to_vec()],
            identity.private_key_der().to_vec(),
        )
        .expect("WebSocket TLS identity");
        // The ticket route returns the certificate and the browser listener presents it too, but the
        // identity `net.quic.identity=dev` makes cannot be read back from the options. The script
        // makes the identity itself and gives it to every listener.
        let options = NetworkServerOptions::from_launch(&values, auth)
            .expect("shared server options")
            .with_quic_identity(identity.server_identity())
            .with_websocket_security(security);
        let session = cx.resource::<NetSession>().expect("networking package");
        self.messages = Some(Messages::new(&session));
        session
            .start_server_with_options(options, Duration::from_secs(5))
            .expect("server start");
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
        http.start(HttpServerOptions::from_launch(&values).expect("HTTP address"))
            .expect("HTTP listener");
        http.set_ready(false).expect("close admission");
    }
}

impl Update for NativeServerProbe {
    fn update(&mut self, cx: &mut ScriptCtx) {
        if let Some(client) = &mut self.client {
            let session = cx.resource::<NetSession>().expect("networking package");
            if client.update(&session) {
                cx.resource::<acacia::app::AppExit>()
                    .expect("application exit resource")
                    .request();
            }
            return;
        }
        let session = cx.resource::<NetSession>().expect("networking package");
        if !session.is_server() && !session.is_host() {
            return;
        }
        drop(session);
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
            .update(&cx.resource::<NetSession>().expect("networking package"));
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
                let values = cx.resource::<LaunchValues>().expect("launch values");
                let allowed = values.get("net.ws.origins").unwrap_or_default();
                tickets::with_cors(response, request.headers.get("origin"), allowed)
            } else {
                response
            };
            let _ = http.complete(request.generation, request.request_id, response);
        }
    }
}

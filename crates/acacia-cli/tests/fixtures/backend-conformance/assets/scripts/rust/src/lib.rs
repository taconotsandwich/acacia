use std::{io::Read, sync::Arc, time::Duration};

use acacia::app::LaunchValues;
use acacia::networking::{
    JoinTicketAuthenticator, JoinTicketSigningKey, JoinTicketValidationOptions, NetSession,
    NetworkServerOptions, QuicLocalDevelopmentIdentity, WebSocketServerSecurity,
};
use acacia::script::{script, ScriptCtx, Start, Update};

#[cfg(feature = "gameplay")]
mod gameplay;

mod http;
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
    http: Option<Arc<http::State>>,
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
        let tickets = Tickets::new(key, identity.certificate_der());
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
        self.http = Some(http::start(
            values.get("http.listen").expect("HTTP address"),
            tickets,
            values.get("net.ws.origins").unwrap_or_default().to_owned(),
        ));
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
        self.http.as_ref().expect("HTTP service").set_ticks(self.ticks);
    }
}

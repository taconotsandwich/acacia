//! The window over a real session, whose provider judges what is typed.

use acacia_net::SessionRole;
use acacia_net::engine::NetSessionEngine as _;
use std::cell::RefCell;

use acacia_app::App;
use acacia_editor_protocol::routes::api;
use acacia_inspection::{InspectionRegistry, InspectionRequest, PlaySessionId};
use acacia_net::core::transport::TransportChoice;
use acacia_net::core::transport::loopback::LoopbackFabric;
use acacia_net::inspection::NET_INSPECTION_DOMAIN;
use acacia_net::{NetPlugin, NetSession};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

use super::link::LinkField;
use super::model::NetworkModel;

const ADDRESS: &str = "127.0.0.1:1";

/// A Play of one game, `server`, whose session listens.
struct ListeningServer {
    app: RefCell<App>,
    play: PlaySessionId,
}

impl ListeningServer {
    fn new() -> Self {
        let mut app = App::new();
        app.add_plugin(
            NetPlugin::new()
                .transport(TransportChoice::Loopback {
                    fabric: LoopbackFabric::new(),
                    local: ADDRESS.parse().unwrap(),
                })
                .same_thread(),
        );
        app.world
            .resource::<NetSession>()
            .start_authority_at(SessionRole::Server, ADDRESS.parse().unwrap(), None)
            .unwrap();
        app.update();
        Self {
            app: RefCell::new(app),
            play: PlaySessionId::fresh(),
        }
    }

    /// What the editor's routes answer for the game.
    fn answer(&self, route: &str, arguments: &Value) -> Value {
        let mut app = self.app.borrow_mut();
        let registry = InspectionRegistry::from_world(&app.world);
        let query = STANDARD
            .decode(arguments["command"].as_str().unwrap_or_default())
            .unwrap();
        let request = InspectionRequest {
            session: self.play,
            domain: NET_INSPECTION_DOMAIN.to_owned(),
            query,
        };
        let reply = match route {
            api::EDITOR_SESSION_APPLICATION_PLAY_MODE_STATE => return json!("Playing"),
            api::EDITOR_SESSION_SNAPSHOT => {
                return json!({ "playInstances": [{ "name": "server", "state": "Playing", "waitsFor": [] }] });
            }
            api::EDITOR_SESSION_PLAY_SESSION => return json!({ "session": self.play.to_string() }),
            api::EDITOR_SESSION_PLAY_INSPECT => registry.answer_capture(Some(self.play), 1, request, &app.world),
            api::EDITOR_SESSION_PLAY_COMMAND => registry.answer_command(Some(self.play), 1, request, &mut app.world),
            other => panic!("the window has no use for '{other}'"),
        };
        match reply {
            Ok(snapshot) => {
                let records: Vec<Value> = snapshot
                    .records
                    .iter()
                    .map(|record| json!({ "payload": STANDARD.encode(&record.payload) }))
                    .collect();
                json!({ "status": "ok", "records": records })
            }
            Err(unavailable) => {
                json!({ "status": "unavailable", "reason": "provider_failed", "detail": unavailable.to_string() })
            }
        }
    }

    /// The link the game simulates after `text` is typed for `field` and
    /// applied, and why the value was refused.
    fn apply(&self, field: LinkField, text: &str) -> (String, Option<String>) {
        let routes = |route: &str, arguments: Value| Ok(self.answer(route, &arguments));
        let mut model = NetworkModel::default();
        model.refresh(&routes, &std::time::Instant::now).unwrap();
        model.type_link(field, text.to_owned());
        model.apply(&routes);
        self.app.borrow_mut().update();
        model.refresh(&routes, &std::time::Instant::now).unwrap();
        let mut view = model.view();
        let refusals = view
            .link
            .expect("the session runs")
            .fields
            .map(|field| field.refused.then_some(field.note));
        for (other, refusal) in LinkField::ALL.into_iter().zip(&refusals) {
            assert!(other == field || refusal.is_none(), "{other:?}: {refusal:?}");
        }
        let [latency, jitter, loss] = refusals;
        (view.games.remove(0).link, latency.or(jitter).or(loss))
    }
}

#[test]
fn a_game_takes_the_values_its_launch_keys_take_and_says_why_it_refuses_others() {
    for (field, taken, link, refused) in [
        (LinkField::Latency, "10000", "10000 ms ± 0 ms, 0 % loss", "10001"),
        (LinkField::Jitter, "10000", "0 ms ± 10000 ms, 0 % loss", "10001"),
        (LinkField::Loss, "99.5", "0 ms ± 0 ms, 99.5 % loss", "100"),
    ] {
        let server = ListeningServer::new();
        let link = format!("Simulates {link}");
        assert_eq!(server.apply(field, taken), (link.clone(), None));

        let (simulated, refusal) = server.apply(field, refused);

        assert_eq!(simulated, link, "a refused value changes nothing");
        let refusal = refusal.expect("the value is refused");
        let start = format!("`{}` needs {}", field.key(), field.form());
        assert!(refusal.starts_with(&start), "{refusal}");
    }
}

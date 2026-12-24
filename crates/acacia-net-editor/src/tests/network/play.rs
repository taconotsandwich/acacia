//! The editor's routes over games that answer what a test gives them.

use std::cell::RefCell;

use acacia_binary::typed_payload;
use acacia_editor_protocol::routes::api;
use acacia_net::inspection::{
    NET_INSPECTION_COMMAND_PAYLOAD, NET_INSPECTION_DOMAIN, NET_INSPECTION_PAYLOAD, NetInspection, NetInspectionCommand,
    NetSessionRoleSnapshot, NetSessionStateSnapshot, NetStatsSnapshot,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

use super::games::Failure;

/// The routes the window asks, over the games of one Play.
pub(super) struct FakePlay {
    pub(super) mode: &'static str,
    pub(super) games: Vec<FakeGame>,
    /// Why every route fails.
    pub(super) broken: Option<&'static str>,
    asked: Vec<(String, Value)>,
}

pub(super) struct FakeGame {
    pub(super) name: &'static str,
    pub(super) state: &'static str,
    pub(super) waits_for: Vec<&'static str>,
    /// The Play session, `None` for a game that cannot be inspected yet.
    pub(super) play: Option<&'static str>,
    pub(super) records: Vec<NetInspection>,
    /// The reason and detail of an answer without records.
    pub(super) unavailable: Option<(&'static str, &'static str)>,
    /// Why the game refuses each command.
    pub(super) refuses: Option<&'static str>,
}

impl FakePlay {
    pub(super) fn new(games: Vec<FakeGame>) -> Self {
        Self {
            mode: "Playing",
            games,
            broken: None,
            asked: Vec::new(),
        }
    }

    /// The routes asked since the last call, each with the game it named.
    pub(super) fn asked(&mut self) -> Vec<(String, String)> {
        std::mem::take(&mut self.asked)
            .into_iter()
            .map(|(route, arguments)| {
                let game = arguments["instance"].as_str().unwrap_or_default().to_owned();
                (route, game)
            })
            .collect()
    }

    /// The games asked for a change of their link since the last call.
    pub(super) fn commanded(&mut self) -> Vec<String> {
        self.asked()
            .into_iter()
            .filter(|(route, _)| route == api::EDITOR_SESSION_PLAY_COMMAND)
            .map(|(_, game)| game)
            .collect()
    }

    pub(super) fn game(&mut self, name: &str) -> &mut FakeGame {
        self.games
            .iter_mut()
            .find(|game| game.name == name)
            .expect("a game of the test")
    }

    pub(super) fn answer(&mut self, route: &str, arguments: &Value) -> Result<Value, String> {
        self.asked.push((route.to_owned(), arguments.clone()));
        if let Some(reason) = self.broken {
            return Err(reason.to_owned());
        }
        match route {
            api::EDITOR_SESSION_APPLICATION_PLAY_MODE_STATE => return Ok(json!(self.mode)),
            api::EDITOR_SESSION_SNAPSHOT => return Ok(self.snapshot()),
            _ => {}
        }
        let name = arguments["instance"]
            .as_str()
            .expect("the window names the game it asks");
        let game = self
            .games
            .iter_mut()
            .find(|game| game.name == name && matches!(game.state, "Playing" | "Paused"))
            .ok_or_else(|| format!("Play has no running game '{name}'."))?;
        if route == api::EDITOR_SESSION_PLAY_SESSION {
            return Ok(json!({ "session": game.play }));
        }
        let asked = arguments["session"].as_str().expect("the window names the session");
        if game.play != Some(asked) {
            return Ok(json!({ "status": "unavailable", "reason": "stale_session", "detail": "another start" }));
        }
        assert_eq!(arguments["domain"], NET_INSPECTION_DOMAIN);
        match route {
            api::EDITOR_SESSION_PLAY_INSPECT => Ok(game.records()),
            api::EDITOR_SESSION_PLAY_COMMAND => {
                let command = arguments["command"].as_str().expect("a command of base64 bytes");
                Ok(game.command(&STANDARD.decode(command).unwrap()))
            }
            _ => Err(format!("The window has no use for '{route}'")),
        }
    }

    fn snapshot(&self) -> Value {
        let games: Vec<Value> = self
            .games
            .iter()
            .map(|game| {
                let waits_for: Vec<Value> = game
                    .waits_for
                    .iter()
                    .map(|awaited| json!({ "instance": awaited, "key": "net.bound.quic" }))
                    .collect();
                json!({ "name": game.name, "state": game.state, "frame": 7, "waitsFor": waits_for })
            })
            .collect();
        json!({ "projectName": "Test", "playInstances": games, "playFocus": 0 })
    }
}

impl FakeGame {
    /// A game that plays with the session `inspection`.
    pub(super) fn playing(name: &'static str, inspection: NetInspection) -> Self {
        Self {
            name,
            state: "Playing",
            waits_for: Vec::new(),
            play: Some("first"),
            records: vec![inspection],
            unavailable: None,
            refuses: None,
        }
    }

    pub(super) fn inspection(&mut self) -> &mut NetInspection {
        &mut self.records[0]
    }

    pub(super) fn count(&mut self, received: u64, sent: u64) {
        self.inspection().stats = Some(NetStatsSnapshot {
            bytes_received: received,
            bytes_sent: sent,
            ..NetStatsSnapshot::default()
        });
    }

    fn records(&self) -> Value {
        if let Some((reason, detail)) = self.unavailable {
            return json!({ "status": "unavailable", "reason": reason, "detail": detail });
        }
        let records: Vec<Value> = self
            .records
            .iter()
            .map(|inspection| {
                let payload = typed_payload::encode(NET_INSPECTION_PAYLOAD, inspection).unwrap();
                json!({ "entity": "0", "graph": null, "payload": STANDARD.encode(payload) })
            })
            .collect();
        json!({ "status": "ok", "session": self.play, "domain": NET_INSPECTION_DOMAIN, "frame": 7, "records": records })
    }

    fn command(&mut self, command: &[u8]) -> Value {
        if let Some(detail) = self.refuses {
            return json!({ "status": "unavailable", "reason": "provider_failed", "detail": detail });
        }
        let NetInspectionCommand::SetLinkConditions {
            latency_ms,
            jitter_ms,
            loss_percent,
        } = typed_payload::decode(NET_INSPECTION_COMMAND_PAYLOAD, command).unwrap();
        for inspection in &mut self.records {
            let link = &mut inspection.link_conditions;
            link.latency_ms = latency_ms.unwrap_or(link.latency_ms);
            link.jitter_ms = jitter_ms.unwrap_or(link.jitter_ms);
            link.loss_percent = loss_percent.unwrap_or(link.loss_percent);
        }
        self.records()
    }
}

/// The record of a session that runs and has counted nothing.
pub(super) fn session(role: NetSessionRoleSnapshot, state: NetSessionStateSnapshot) -> NetInspection {
    NetInspection {
        has_session: true,
        session_role: role,
        session_state: state,
        generation: 1,
        stats: Some(NetStatsSnapshot::default()),
        ..NetInspection::default()
    }
}

/// A server that listens and a client that is connected to it.
pub(super) fn server_and_client() -> Vec<FakeGame> {
    vec![
        FakeGame::playing(
            "server",
            session(NetSessionRoleSnapshot::Server, NetSessionStateSnapshot::Listening),
        ),
        FakeGame::playing(
            "client",
            session(NetSessionRoleSnapshot::Client, NetSessionStateSnapshot::Running),
        ),
    ]
}

/// The routes of `play` as the model asks them.
pub(super) fn routes(play: &RefCell<FakePlay>) -> impl Fn(&str, Value) -> Result<Value, Failure> + '_ {
    move |route, arguments| Ok(play.borrow_mut().answer(route, &arguments)?)
}

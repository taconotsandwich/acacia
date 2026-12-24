//! What the window asks of the games of Play, through the editor's routes.

use std::error::Error;

use acacia_editor_protocol::routes::api;
use acacia_net::inspection::{
    NET_INSPECTION_DOMAIN, NetInspection, NetInspectionCommand, decode_net_inspection, encode_net_inspection_command,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

pub(super) type Failure = Box<dyn Error + Send + Sync>;

/// Invokes an editor route with its arguments.
pub(super) type Routes<'a> = &'a dyn Fn(&str, Value) -> Result<Value, Failure>;

/// What is known of the network of one game.
#[derive(Debug)]
pub(super) enum GameNetwork {
    /// The game does not run, so it was not asked. The text says what it does.
    Idle(String),
    NoNetworking,
    NoSession,
    /// The game gave no record, and this is why.
    Failed(String),
    Session(Box<SessionCapture>),
}

/// The record a game answered with.
#[derive(Debug)]
pub(super) struct SessionCapture {
    /// The Play session of the game, which another start of it does not share.
    pub(super) play: String,
    pub(super) inspection: NetInspection,
}

impl GameNetwork {
    /// The record, or why there is none, in words that follow the name of the
    /// game.
    pub(super) fn session(&self) -> Result<&SessionCapture, String> {
        match self {
            Self::Idle(doing) => Err(format!("does not run ({doing})")),
            Self::NoNetworking => Err("runs without networking".to_owned()),
            Self::NoSession => Err("has no network session".to_owned()),
            Self::Failed(reason) => Err(format!("gave no answer: {}", reason.trim_end_matches('.'))),
            Self::Session(capture) => Ok(capture),
        }
    }
}

/// A game in the editor's snapshot of the session.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PlayGame {
    pub(super) name: String,
    state: String,
    waits_for: Vec<AwaitedValue>,
    /// The Play session of the game, once it was asked for it. It stays the
    /// same for as long as the game runs, and every other question names it.
    #[serde(skip)]
    play: Option<String>,
}

#[derive(Debug, Deserialize)]
struct AwaitedValue {
    instance: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SessionSnapshot {
    play_instances: Vec<PlayGame>,
}

#[derive(Deserialize)]
struct PlaySession {
    session: Option<String>,
}

#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "lowercase")]
enum Reply {
    Ok { records: Vec<Record> },
    Unavailable { reason: String, detail: String },
}

#[derive(Deserialize)]
struct Record {
    payload: String,
}

/// The games of Play, none without Play. The snapshot that names them holds
/// the whole project, so it is only taken while Play runs.
pub(super) fn listed(routes: Routes<'_>) -> Result<Vec<PlayGame>, Failure> {
    let mode: String = ask(routes, api::EDITOR_SESSION_APPLICATION_PLAY_MODE_STATE, json!({}))?;
    if mode == "Edit" {
        return Ok(Vec::new());
    }
    let snapshot: SessionSnapshot = ask(routes, api::EDITOR_SESSION_SNAPSHOT, json!({}))?;
    Ok(snapshot.play_instances)
}

impl PlayGame {
    pub(super) fn runs(&self) -> bool {
        matches!(self.state.as_str(), "Playing" | "Paused")
    }

    /// Whether the game ran and will not run again in this Play.
    pub(super) fn ended(&self) -> bool {
        matches!(self.state.as_str(), "Stopped" | "Failed")
    }
}

/// Capture the network of `game`, unless it does not run: a route finds only
/// the games that do.
pub(super) fn capture(routes: Routes<'_>, game: &mut PlayGame) -> GameNetwork {
    if !game.runs() {
        let doing = match game.waits_for.as_slice() {
            [] => game.state.to_lowercase(),
            [awaited, ..] => format!("waits for {}", awaited.instance),
        };
        return GameNetwork::Idle(doing);
    }
    inspect(routes, game, api::EDITOR_SESSION_PLAY_INSPECT, None)
        .unwrap_or_else(|failure| GameNetwork::Failed(failure.to_string()))
}

/// Give `command` to `game`, which answers with a new record.
pub(super) fn command(
    routes: Routes<'_>,
    game: &mut PlayGame,
    command: &NetInspectionCommand,
) -> Result<GameNetwork, Failure> {
    let command = STANDARD.encode(encode_net_inspection_command(command)?);
    inspect(routes, game, api::EDITOR_SESSION_PLAY_COMMAND, Some(command))
}

fn inspect(
    routes: Routes<'_>,
    game: &mut PlayGame,
    route: &str,
    command: Option<String>,
) -> Result<GameNetwork, Failure> {
    let play = match &game.play {
        Some(play) => play.clone(),
        None => {
            let arguments = json!({ "instance": game.name });
            let running: PlaySession = ask(routes, api::EDITOR_SESSION_PLAY_SESSION, arguments)?;
            let play = running.session.ok_or("it cannot be inspected yet")?;
            game.play.insert(play).clone()
        }
    };
    let mut arguments = json!({ "instance": game.name, "session": play, "domain": NET_INSPECTION_DOMAIN });
    if let Some(command) = command {
        arguments["command"] = Value::String(command);
    }
    let records = match ask(routes, route, arguments)? {
        Reply::Ok { records } => records,
        Reply::Unavailable { reason, .. } if reason == "unknown_domain" => return Ok(GameNetwork::NoNetworking),
        Reply::Unavailable { detail, .. } => return Err(detail.into()),
    };
    let Some(record) = records.first() else {
        return Ok(GameNetwork::NoSession);
    };
    let inspection = decode_net_inspection(&STANDARD.decode(&record.payload)?)?;
    Ok(if inspection.has_session {
        GameNetwork::Session(Box::new(SessionCapture { play, inspection }))
    } else {
        GameNetwork::NoSession
    })
}

fn ask<T: DeserializeOwned>(routes: Routes<'_>, route: &str, arguments: Value) -> Result<T, Failure> {
    let answer = routes(route, arguments)?;
    serde_json::from_value(answer).map_err(|error| format!("Route '{route}' answered in another form: {error}").into())
}

//! What the window shows and changes, apart from its document.

use std::time::Instant;

use acacia_net::inspection::{
    NetConnectionSnapshot, NetLinkConditionsSnapshot, NetSessionRoleSnapshot, NetSessionStateSnapshot,
    NetTransportKindSnapshot,
};

use super::counters::{Counter, counted};
use super::games::{self, Failure, GameNetwork, PlayGame, Routes, SessionCapture};
use super::link::{COMMON_LINKS, LinkField, LinkForm, describe};
use super::rates::{Traffic, TrafficSample, bytes_per_second};

/// What a column shows while there is nothing to tell.
const NOTHING: &str = "-";

#[derive(Debug, Default)]
pub(super) struct NetworkModel {
    games: Vec<Game>,
    /// Whether `games` holds until Play changes, so that it need not be listed
    /// again before.
    settled: bool,
    chosen: Option<String>,
    all_games: bool,
    form: LinkForm,
    answers: Vec<LinkAnswer>,
}

/// A game of Play and what its last capture says.
#[derive(Debug)]
struct Game {
    listed: PlayGame,
    network: GameNetwork,
    sample: Option<TrafficSample>,
    traffic: Option<Traffic>,
}

/// What the window shows. Two that are equal look the same.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct NetworkView {
    /// Why the chosen game shows no session, or nothing.
    pub(super) note: String,
    pub(super) games: Vec<GameRow>,
    /// The connections and counters of the chosen game, when it has a session.
    pub(super) details: Option<GameDetails>,
    /// The simulated link, when a game has a session that can take one.
    pub(super) link: Option<LinkView>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct GameRow {
    pub(super) name: String,
    pub(super) role: &'static str,
    pub(super) state: String,
    pub(super) peers: String,
    pub(super) received: String,
    pub(super) sent: String,
    /// What the game simulates, empty for nothing.
    pub(super) link: String,
    pub(super) chosen: bool,
    pub(super) trouble: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct GameDetails {
    pub(super) game: String,
    pub(super) connections: Vec<ConnectionRow>,
    pub(super) counters: Vec<Counter>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct ConnectionRow {
    pub(super) id: String,
    pub(super) address: String,
    pub(super) transport: &'static str,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct LinkView {
    /// Which games a change goes to.
    pub(super) target: String,
    pub(super) all_games: bool,
    /// In the order of [`LinkField::ALL`].
    pub(super) fields: [FieldView; LinkField::ALL.len()],
    pub(super) answers: Vec<LinkAnswer>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct FieldView {
    pub(super) text: String,
    /// Why the value was refused, or which values there are.
    pub(super) note: String,
    pub(super) refused: bool,
}

/// What one game answered to a change of its link.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct LinkAnswer {
    pub(super) game: String,
    pub(super) text: String,
    pub(super) refused: bool,
}

impl NetworkModel {
    /// Play started, paused or ended, so its games are others now.
    pub(super) fn play_changed(&mut self) {
        self.settled = false;
    }

    /// Capture every game of Play. `clock` tells when each has answered.
    pub(super) fn refresh(&mut self, routes: Routes<'_>, clock: &dyn Fn() -> Instant) -> Result<(), Failure> {
        let listed = if self.settled {
            std::mem::take(&mut self.games)
                .into_iter()
                .map(|game| (game.listed, game.sample))
                .collect()
        } else {
            self.list(routes)?
        };
        self.games = listed
            .into_iter()
            .map(|(game, earlier)| Game::capture(game, earlier, routes, clock))
            .collect();
        self.settled = self.games.iter().all(Game::is_settled);
        Ok(())
    }

    /// The games as Play has them now, each with its sample of the last
    /// capture.
    fn list(&mut self, routes: Routes<'_>) -> Result<Vec<(PlayGame, Option<TrafficSample>)>, Failure> {
        let listed = games::listed(routes)?;
        if listed.is_empty() {
            self.answers.clear();
            self.form.clear_refusals();
        }
        let mut before = std::mem::take(&mut self.games);
        Ok(listed
            .into_iter()
            .map(|game| {
                let earlier = before
                    .iter_mut()
                    .find(|earlier| earlier.listed.name == game.name)
                    .and_then(|earlier| earlier.sample.take());
                (game, earlier)
            })
            .collect())
    }

    /// Open the row of the game `name`.
    pub(super) fn choose(&mut self, name: &str) {
        self.chosen = Some(name.to_owned());
    }

    /// Change the link of every game instead of the chosen one, or the other
    /// way around.
    pub(super) fn toggle_all_games(&mut self) {
        self.all_games = !self.all_games;
    }

    pub(super) fn type_link(&mut self, field: LinkField, text: String) {
        self.form.set_text(field, text);
    }

    /// Fill the fields with the common link at `index` and apply it.
    pub(super) fn apply_common(&mut self, index: usize, routes: Routes<'_>) {
        if let Some(common) = COMMON_LINKS.get(index) {
            self.form.fill(&common.conditions);
            self.apply(routes);
        }
    }

    /// Have the chosen game, or all that have a session, simulate the link in
    /// the fields.
    pub(super) fn apply(&mut self, routes: Routes<'_>) {
        self.answers.clear();
        let Some(command) = self.form.command() else {
            return;
        };
        let chosen = self.chosen().map(|game| game.listed.name.clone());
        for game in &mut self.games {
            let asked = if self.all_games {
                game.network.session().is_ok()
            } else {
                chosen.as_ref() == Some(&game.listed.name)
            };
            if !asked {
                continue;
            }
            let (text, refused) = match games::command(routes, &mut game.listed, &command) {
                Ok(network) => {
                    game.network = network;
                    match game.network.session() {
                        Ok(capture) => (describe(&capture.inspection.link_conditions), false),
                        Err(missing) => (missing, true),
                    }
                }
                Err(failure) => (self.form.refuse(&failure.to_string()), true),
            };
            self.answers.push(LinkAnswer {
                game: game.listed.name.clone(),
                text,
                refused,
            });
        }
    }

    /// The game whose row is open: the one a person chose, or the first.
    fn chosen(&self) -> Option<&Game> {
        self.games
            .iter()
            .find(|game| Some(&game.listed.name) == self.chosen.as_ref())
            .or_else(|| self.games.first())
    }

    pub(super) fn view(&self) -> NetworkView {
        let chosen = self.chosen();
        NetworkView {
            note: chosen.map_or_else(
                || "Start Play to see the network session of each game.".to_owned(),
                Game::note,
            ),
            games: self
                .games
                .iter()
                .map(|game| game.row(chosen.is_some_and(|chosen| chosen.listed.name == game.listed.name)))
                .collect(),
            details: chosen.and_then(Game::details),
            link: self
                .games
                .iter()
                .any(|game| game.network.session().is_ok())
                .then(|| self.link(chosen)),
        }
    }

    fn link(&self, chosen: Option<&Game>) -> LinkView {
        LinkView {
            target: match chosen {
                Some(game) if !self.all_games => format!("Apply to {}", game.listed.name),
                _ => "Apply to all games".to_owned(),
            },
            all_games: self.all_games,
            fields: LinkField::ALL.map(|field| {
                let refusal = self.form.refusal(field);
                FieldView {
                    text: self.form.text(field).to_owned(),
                    note: refusal.unwrap_or(field.form()).to_owned(),
                    refused: refusal.is_some(),
                }
            }),
            answers: self.answers.clone(),
        }
    }
}

impl Game {
    fn capture(
        mut listed: PlayGame,
        earlier: Option<TrafficSample>,
        routes: Routes<'_>,
        clock: &dyn Fn() -> Instant,
    ) -> Self {
        let network = games::capture(routes, &mut listed);
        let at = clock();
        let sample = network
            .session()
            .ok()
            .and_then(|capture| TrafficSample::new(capture, at));
        Self {
            listed,
            traffic: sample.as_ref().zip(earlier).and_then(|(now, then)| now.since(&then)),
            network,
            sample,
        }
    }

    /// Whether the game does what it was listed with for as long as it
    /// answers and Play does not change.
    fn is_settled(&self) -> bool {
        self.listed.ended() || (self.listed.runs() && !matches!(self.network, GameNetwork::Failed(_)))
    }

    fn note(&self) -> String {
        match self.network.session() {
            Ok(capture) if capture.inspection.session_state == NetSessionStateSnapshot::Stopped => {
                format!("The network session of {} does not run.", self.listed.name)
            }
            Ok(_) => String::new(),
            Err(missing) => format!("{} {missing}.", self.listed.name),
        }
    }

    fn row(&self, chosen: bool) -> GameRow {
        let mut row = GameRow {
            name: self.listed.name.clone(),
            role: NOTHING,
            state: String::new(),
            peers: NOTHING.to_owned(),
            received: NOTHING.to_owned(),
            sent: NOTHING.to_owned(),
            link: String::new(),
            chosen,
            trouble: false,
        };
        match self.network.session() {
            Ok(SessionCapture { inspection, .. }) => {
                row.role = role(inspection.session_role);
                row.state = state(inspection.session_state).to_owned();
                row.peers = inspection.connected_peers.to_string();
                if inspection.link_conditions != NetLinkConditionsSnapshot::default() {
                    row.link = format!("Simulates {}", describe(&inspection.link_conditions));
                }
                row.trouble = counted(inspection).iter().any(|counter| counter.trouble);
            }
            Err(missing) => row.state = missing,
        }
        if let Some(traffic) = self.traffic {
            row.received = bytes_per_second(traffic.received);
            row.sent = bytes_per_second(traffic.sent);
        }
        row
    }

    fn details(&self) -> Option<GameDetails> {
        let capture = self.network.session().ok()?;
        Some(GameDetails {
            game: self.listed.name.clone(),
            connections: capture.inspection.connections.iter().map(connection).collect(),
            counters: counted(&capture.inspection),
        })
    }
}

fn role(role: NetSessionRoleSnapshot) -> &'static str {
    match role {
        NetSessionRoleSnapshot::Offline => "Offline",
        NetSessionRoleSnapshot::Client => "Client",
        NetSessionRoleSnapshot::Server => "Server",
        NetSessionRoleSnapshot::Host => "Host",
    }
}

fn state(state: NetSessionStateSnapshot) -> &'static str {
    match state {
        NetSessionStateSnapshot::Stopped => "Stopped",
        NetSessionStateSnapshot::Starting => "Starting",
        NetSessionStateSnapshot::Connecting => "Connecting",
        NetSessionStateSnapshot::Listening => "Listening",
        NetSessionStateSnapshot::Running => "Running",
        NetSessionStateSnapshot::Stopping => "Stopping",
    }
}

/// A game knows no transport for a connection in memory, nor on a server that
/// listens for both kinds.
fn connection(connection: &NetConnectionSnapshot) -> ConnectionRow {
    ConnectionRow {
        id: connection.id.to_string(),
        address: connection.address.to_string(),
        transport: match connection.transport {
            Some(NetTransportKindSnapshot::Quic) => "QUIC",
            Some(NetTransportKindSnapshot::WebSocket) => "WebSocket",
            None => NOTHING,
        },
    }
}

#[cfg(test)]
#[path = "../tests/network/model.rs"]
mod tests;

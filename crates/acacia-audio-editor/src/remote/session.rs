//! One connection at a time to a game, and the changes kept from it, which belong
//! to the project and so outlive any connection.

use std::collections::{HashMap, VecDeque};
use std::net::SocketAddr;
use std::sync::Arc;

use acacia_audio::{AudioEventInspection, AudioLiveEdit, AudioLiveErrorCode};

use crate::live::views::status_line;
use acacia_audio_session_editor::live::{
    LiveClient, LiveCommandId, LiveCommandState, LiveEndpoint, LiveObservation, LiveOptions,
};

use super::changes::{RemoteChange, Standing, keep};
use super::mapping::{Mapped, RemoteHome, map_edit};

const KEPT_NOTES: usize = 8;

/// The files changes live in, as they stand now.
#[derive(Clone, Debug, Default)]
pub struct Texts {
    pub mixer: String,
    /// By asset id. An asset that could not be read says why.
    pub assets: HashMap<String, Result<String, String>>,
}

impl Texts {
    pub fn of(&self, home: &RemoteHome) -> Result<&str, String> {
        match home {
            RemoteHome::Mixer => Ok(&self.mixer),
            RemoteHome::Asset(id) => match self.assets.get(id) {
                Some(Ok(text)) => Ok(text),
                Some(Err(reason)) => Err(reason.clone()),
                None => Err(format!("Asset {id} has not been read.")),
            },
        }
    }
}

/// An edit sent and not yet answered, with what it means if the game takes it.
struct Played {
    id: LiveCommandId,
    mapped: Mapped,
    runtime: u64,
}

#[derive(Default)]
pub struct RemoteSession {
    client: Option<LiveClient>,
    played: Vec<Played>,
    rows: Vec<RemoteChange>,
    notes: VecDeque<String>,
}

impl RemoteSession {
    /// Connect to the game at `address`, in place of any connection now held. An
    /// address or token that cannot be used leaves that connection as it is.
    pub fn connect(
        &mut self,
        address: &str,
        token: &str,
        options: LiveOptions,
    ) -> Result<(), String> {
        let address: SocketAddr = address
            .trim()
            .parse()
            .map_err(|_| format!("'{}' is not an address and port.", address.trim()))?;
        if token.is_empty() {
            return Err("The game's live-update token is needed to connect.".to_owned());
        }
        let endpoint = LiveEndpoint {
            address,
            token: token.to_owned(),
        };
        let client = LiveClient::connect(endpoint, options)?;
        self.give_up_on_played();
        self.client = Some(client);
        Ok(())
    }

    /// Let go of the game. What was kept stays, as the project's.
    pub fn disconnect(&mut self) {
        self.give_up_on_played();
        self.client = None;
    }

    fn give_up_on_played(&mut self) {
        for _ in std::mem::take(&mut self.played) {
            self.note(
                "An edit was still unanswered when the connection ended: it may have played.",
            );
        }
    }

    fn note(&mut self, note: impl Into<String>) {
        if self.notes.len() == KEPT_NOTES {
            self.notes.pop_front();
        }
        self.notes.push_back(note.into());
    }

    /// Take in what the game has answered. `texts` is the files as they stand.
    pub fn update(&mut self, texts: &Texts) {
        let Some(client) = self.client.as_mut() else {
            return;
        };
        client.update();
        let answers: Vec<Option<LiveCommandState>> = self
            .played
            .iter()
            .map(|played| client.command(played.id).cloned())
            .collect();
        let played = std::mem::take(&mut self.played);
        for (played, answer) in played.into_iter().zip(answers) {
            match answer {
                Some(LiveCommandState::Pending) => self.played.push(played),
                Some(LiveCommandState::Accepted { .. } | LiveCommandState::Observed { .. }) => {
                    self.taken(played, texts);
                }
                Some(LiveCommandState::Rejected { code, message }) => {
                    self.note(refusal(code, &message));
                }
                Some(LiveCommandState::Lost { reason }) => {
                    self.note(format!("Not known to have played: {reason}"));
                }
                None => self.note("The game's answer to an edit was forgotten."),
            }
        }
    }

    fn taken(&mut self, played: Played, texts: &Texts) {
        match played.mapped {
            Mapped::Persistent { target, value } => {
                let home = target.home();
                keep(
                    &mut self.rows,
                    target,
                    value,
                    played.runtime,
                    texts.of(&home),
                );
            }
            Mapped::Transient(reason) => self.note(format!("Played. {reason}")),
        }
    }

    /// Where the connection stands, in words.
    pub fn status_text(&self) -> String {
        match &self.client {
            None => "Not connected.".to_owned(),
            Some(client) => status_line(Some(client.status()), client.observation().is_some()),
        }
    }

    /// The newest report from the game, even from a connection since lost.
    pub fn observation(&self) -> Option<&Arc<LiveObservation>> {
        self.client.as_ref()?.observation()
    }

    /// Play `edit`, made from the newest report. A change is kept only once the
    /// game has taken it, so nothing it refused can reach the project.
    pub fn play(
        &mut self,
        edit: AudioLiveEdit,
        event_asset: &dyn Fn(&AudioEventInspection) -> Result<String, String>,
    ) -> Result<(), String> {
        let client = self.client.as_mut().ok_or("Not connected.")?;
        let observation = client
            .observation()
            .ok_or("The game's audio has not been inspected yet.")?
            .clone();
        let mapped = map_edit(&edit, &observation.snapshot, event_asset);
        let id = client.send(edit)?;
        self.played.push(Played {
            id,
            mapped,
            runtime: observation.runtime,
        });
        Ok(())
    }

    pub fn changes(&self) -> &[RemoteChange] {
        &self.rows
    }

    pub fn discard(&mut self, rows: &[usize]) {
        let mut row = 0;
        self.rows.retain(|_| {
            row += 1;
            !rows.contains(&(row - 1))
        });
    }

    /// How many changes the file does not hold yet.
    pub fn pending(&self, texts: &Texts) -> usize {
        self.rows
            .iter()
            .filter(|row| row.standing(texts.of(&row.target.home())) == Standing::Pending)
            .count()
    }

    /// The files the kept changes live in, and those of edits still unanswered,
    /// because a change's base is read from its file when the answer comes.
    pub fn homes(&self) -> Vec<RemoteHome> {
        let unanswered = self
            .played
            .iter()
            .filter_map(|played| match &played.mapped {
                Mapped::Persistent { target, .. } => Some(target),
                Mapped::Transient(_) => None,
            });
        let mut homes = Vec::new();
        for target in self.rows.iter().map(|row| &row.target).chain(unanswered) {
            let home = target.home();
            if !homes.contains(&home) {
                homes.push(home);
            }
        }
        homes
    }

    pub fn notes_text(&self) -> String {
        Vec::from(self.notes.clone()).join("\n")
    }

    /// The kept changes, numbered as rows are named.
    pub fn rows_text(&self, texts: &Texts) -> String {
        let runtime = self.observation().map(|observation| observation.runtime);
        let lines: Vec<String> = self
            .rows
            .iter()
            .enumerate()
            .map(|(index, row)| {
                let standing = row.standing(texts.of(&row.target.home()));
                format!("{} {}", index + 1, row.text(&standing, runtime))
            })
            .collect();
        lines.join("\n")
    }
}

fn refusal(code: AudioLiveErrorCode, message: &str) -> String {
    match code {
        AudioLiveErrorCode::StaleRuntime => {
            "The game restarted before this reached it, so nothing changed. Play it again."
                .to_owned()
        }
        _ => format!("The game refused this: {message}"),
    }
}

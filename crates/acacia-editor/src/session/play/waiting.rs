//! The games of Play that wait for what another one publishes: what each
//! misses, when it starts, and when its waiting ends Play.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use acacia_node::NodeFile;
use acacia_project::play_plan::{InstanceView, LaunchReference, ReferenceSource, ResolvedInstance};

use crate::play::{PlayError, PlayLaunchValue, PlaySessionState};

use super::error::{PlayInstanceError, SessionPlayError};
use super::instance::PlayInstance;
use super::{GameStart, PlayAwaitedValue, PlayDomain};

/// The longest a game waits for a value while Play plays.
pub(super) const LONGEST_WAIT: Duration = Duration::from_secs(30);

/// The newest value of each key the games published, by the game's name.
type PublishedValues = BTreeMap<String, BTreeMap<String, String>>;

/// A game that has not started, with what it still waits for.
#[derive(Debug)]
pub(super) struct WaitingGame {
    instance: ResolvedInstance,
    world: Arc<NodeFile>,
    /// The launch values of the game, whole once nothing is missing.
    launch_values: Vec<PlayLaunchValue>,
    missing: Vec<PlayAwaitedValue>,
}

impl WaitingGame {
    pub(super) fn new(start: GameStart) -> Self {
        let mut game = Self {
            instance: start.instance,
            world: start.world,
            launch_values: Vec::new(),
            missing: Vec::new(),
        };
        game.look_among(&PublishedValues::new());
        game
    }

    pub(super) fn world(&self) -> &NodeFile {
        &self.world
    }

    pub(super) fn view(&self) -> InstanceView {
        self.instance.view()
    }

    pub(super) fn launch_values(&self) -> &[PlayLaunchValue] {
        &self.launch_values
    }

    /// The values the game refers to that no game has published.
    pub(super) fn missing(&self) -> &[PlayAwaitedValue] {
        &self.missing
    }

    /// Take what the game refers to from `published`.
    fn look_among(&mut self, published: &PublishedValues) {
        let (values, missing) = read_launch_values(&self.instance, published);
        self.launch_values = values
            .into_iter()
            .map(|(key, value)| PlayLaunchValue::new(key, value))
            .collect();
        self.missing = missing.into_iter().map(awaited_value).collect();
    }
}

pub(super) fn awaited_value(reference: LaunchReference) -> PlayAwaitedValue {
    let instance = match reference.source {
        ReferenceSource::Instance(name) => name,
        ReferenceSource::Session => "session".to_owned(),
    };
    PlayAwaitedValue {
        instance,
        key: reference.key,
    }
}

/// The launch values of `instance`, and every reference among them that has
/// no value in `published`. Those read as empty text.
pub(super) fn read_launch_values(
    instance: &ResolvedInstance,
    published: &PublishedValues,
) -> (BTreeMap<String, String>, Vec<LaunchReference>) {
    let mut published = published.clone();
    let mut session = BTreeMap::new();
    let mut missing = Vec::new();
    loop {
        let reference = match instance.launch_values(&published, &session) {
            Ok(values) => return (values, missing),
            Err(reference) => reference,
        };
        let values = match &reference.source {
            ReferenceSource::Instance(name) => published.entry(name.clone()).or_default(),
            ReferenceSource::Session => &mut session,
        };
        values.insert(reference.key.clone(), String::new());
        missing.push(reference);
    }
}

/// How long Play has played since it was entered. A paused game publishes
/// nothing, so the time Play is paused does not count.
#[derive(Debug, Default)]
pub(super) struct PlayingTime {
    /// The time before `since`.
    counted: Duration,
    /// When Play last began to play, while it does.
    since: Option<Instant>,
}

impl PlayingTime {
    /// Count from now on when Play plays, and hold otherwise.
    pub(super) fn follow(&mut self, state: PlaySessionState) {
        *self = Self {
            counted: self.total(),
            since: (state == PlaySessionState::Playing).then(Instant::now),
        };
    }

    fn total(&self) -> Duration {
        self.counted + self.since.map_or(Duration::ZERO, |since| since.elapsed())
    }
}

#[cfg(test)]
impl crate::session::EditorSession {
    /// Count `time` more, as if it passed now. It counts only while Play
    /// plays.
    pub(super) fn pass_playing_time(&mut self, time: Duration) {
        let playing_time = &mut self.play.playing_time;
        if playing_time.since.is_some() {
            playing_time.counted += time;
        }
    }
}

/// A game that refused to start, with the error as its backend raised it.
pub(super) struct RefusedGame {
    name: String,
    pub(super) error: PlayError,
}

impl RefusedGame {
    pub(super) fn into_failure(self) -> PlayInstanceError {
        PlayInstanceError {
            name: self.name,
            source: SessionPlayError::StartFailed(Box::new(self.error)),
        }
    }
}

impl PlayDomain {
    /// Look among what the games published for the values others wait for.
    /// A game that ended still answers with what it published before.
    pub(super) fn look_for_awaited_values(&mut self) {
        if !self.instances.iter().any(PlayInstance::is_waiting) {
            return;
        }
        let published = self
            .instances
            .iter()
            .map(|game| {
                let values = game.published_values().iter();
                let values = values.map(|published| (published.key.clone(), published.value.clone()));
                (game.name().to_owned(), values.collect())
            })
            .collect();
        for waiting in self.instances.iter_mut().filter_map(|game| game.waiting.as_mut()) {
            waiting.look_among(&published);
        }
    }

    /// Start each game that waits for nothing more, in the order of the plan
    /// and up to the first refusal, and say whether any started.
    pub(super) fn start_ready_games(&mut self, project_root: &Path) -> Result<bool, RefusedGame> {
        let mut started = false;
        for instance in &mut self.instances {
            let Some(game) = instance.waiting.take_if(|game| game.missing.is_empty()) else {
                continue;
            };
            let entered = instance.enter(&game, project_root, &self.game_view);
            self.game_view.follow_refusal(instance);
            self.logs.extend(instance.take_logs());
            entered.map_err(|error| RefusedGame {
                name: instance.name().to_owned(),
                error,
            })?;
            // A game that starts while Play is stepped in a pause holds
            // still with the others.
            if self.session_state == PlaySessionState::Paused {
                instance.state = PlaySessionState::Paused;
            }
            started = true;
        }
        Ok(started)
    }

    /// What ends Play for the games that wait: a value of a game that ended
    /// before it published it, and one that took longer than
    /// [`LONGEST_WAIT`].
    pub(super) fn lost_waits(&self) -> Vec<PlayInstanceError> {
        let late = self.playing_time.total() > LONGEST_WAIT;
        let mut lost = Vec::new();
        for game in &self.instances {
            for value in game.missing_values() {
                let source = if self.has_ended(&value.instance) {
                    SessionPlayError::AwaitedGameEnded(value.clone())
                } else if late {
                    SessionPlayError::AwaitedValueLate(value.clone())
                } else {
                    continue;
                };
                lost.push(PlayInstanceError {
                    name: game.name().to_owned(),
                    source,
                });
            }
        }
        lost
    }

    fn has_ended(&self, name: &str) -> bool {
        self.instances
            .iter()
            .any(|game| game.name() == name && game.has_ended())
    }
}

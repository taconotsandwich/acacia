//! Games beside a test that do what the test of the runner says, in place of
//! those that a plan builds.

use std::{
    collections::VecDeque,
    io::Write,
    mem,
    path::PathBuf,
    sync::{Arc, Mutex, atomic::AtomicBool},
    thread,
    time::{Duration, Instant},
};

use acacia_test::{TestFailure, TestInstanceRole, TestInstanceSpec};

use crate::plan::{GameEvent, PlayPlans, RunningGames, StartGames};

/// What happened in which order. The fake games and the script of a worker
/// write to the same file.
#[derive(Clone)]
pub(crate) struct Journal(Arc<tempfile::TempDir>);

impl Journal {
    pub(crate) fn new() -> Self {
        Self(Arc::new(tempfile::tempdir().unwrap()))
    }

    /// A file beside the journal, by which a script and the games wait for each
    /// other.
    pub(crate) fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    pub(crate) fn write(&self, line: &str) {
        let mut options = std::fs::OpenOptions::new();
        let mut file = options.create(true).append(true).open(self.path("journal")).unwrap();
        file.write_all(format!("{line}\n").as_bytes()).unwrap();
    }

    pub(crate) fn lines(&self) -> Vec<String> {
        let written = std::fs::read_to_string(self.path("journal")).unwrap_or_default();
        written.lines().map(str::to_owned).collect()
    }
}

/// What a set of games does next.
#[derive(Clone)]
pub(crate) enum Step {
    /// This instance prints a line.
    Print(&'static str, String),
    /// Every launch value of the test is there.
    Publish,
    /// This instance publishes this launch value.
    Value(&'static str, &'static str, &'static str),
    /// The test cannot go on, because of this instance if it is one.
    End(Option<&'static str>, &'static str),
    /// Wait until this file is beside the journal.
    Await(&'static str),
    /// Wait until the games are asked to settle.
    AwaitSettle,
    /// Wait until the games are stopped.
    AwaitStop,
    /// Tell nothing any more, not even that the games settled.
    Hang,
}

pub(crate) struct FakeGames {
    journal: Journal,
    /// What the journal calls them.
    label: String,
    games: Vec<(String, TestInstanceRole)>,
    state: Mutex<State>,
}

struct State {
    steps: VecDeque<Step>,
    settling: bool,
    stopped: bool,
}

impl FakeGames {
    /// The other games of a plan: a server and a bot.
    pub(crate) fn new(journal: &Journal, steps: &[Step]) -> Self {
        let games = [("server", TestInstanceRole::Server), ("bot", TestInstanceRole::Client)];
        let games = games.map(|(name, role)| (name.to_owned(), role)).to_vec();
        Self::labeled(journal, "games", games, steps)
    }

    fn labeled(journal: &Journal, label: &str, games: Vec<(String, TestInstanceRole)>, steps: &[Step]) -> Self {
        journal.write(&format!("{label} started"));
        Self {
            journal: journal.clone(),
            label: label.to_owned(),
            games,
            state: Mutex::new(State {
                steps: steps.iter().cloned().collect(),
                settling: false,
                stopped: false,
            }),
        }
    }

    /// What starts such games for each case.
    pub(crate) fn starting(journal: &Journal, steps: &[Step]) -> StartGames {
        let (journal, steps) = (journal.clone(), steps.to_vec());
        Box::new(move || Ok(Box::new(Self::new(&journal, &steps))))
    }
}

impl State {
    fn next(&mut self, journal: &Journal) -> Option<GameEvent> {
        loop {
            let goes_on = match self.steps.front() {
                Some(Step::Await(file)) => journal.path(file).exists(),
                Some(Step::AwaitSettle) => self.settling,
                Some(Step::AwaitStop) => self.stopped,
                Some(Step::Hang) => return None,
                None => false,
                Some(Step::Print(..) | Step::Publish | Step::Value(..) | Step::End(..)) => true,
            };
            if !goes_on {
                return mem::take(&mut self.settling).then_some(GameEvent::Settled);
            }
            match self.steps.pop_front() {
                Some(Step::Print(instance, text)) => {
                    return Some(GameEvent::Line {
                        instance: instance.to_owned(),
                        text,
                    });
                }
                Some(Step::Publish) => {
                    journal.write("values published");
                    let environment = [
                        ("ACACIA_NET_CONNECT", "quic://127.0.0.1:7777"),
                        ("ACACIA_WORLD_STARTUP", "assets/worlds/arena.acacia"),
                        ("ACACIA_INSTANCE_VIEW", "headless"),
                    ];
                    return Some(GameEvent::Ready {
                        environment: environment
                            .map(|(key, value)| (key.to_owned(), value.to_owned()))
                            .into(),
                    });
                }
                Some(Step::Value(instance, key, value)) => {
                    return Some(GameEvent::Published {
                        instance: instance.to_owned(),
                        key: key.to_owned(),
                        value: value.to_owned(),
                    });
                }
                Some(Step::End(instance, message)) => {
                    return Some(GameEvent::Ended {
                        instance: instance.map(str::to_owned),
                        message: message.to_owned(),
                    });
                }
                _ => {}
            }
        }
    }
}

impl RunningGames for FakeGames {
    fn games(&self) -> Vec<(String, TestInstanceRole)> {
        self.games.clone()
    }

    fn next_event(&self, wait: Duration) -> Option<GameEvent> {
        let end = Instant::now() + wait;
        loop {
            let event = self.state.lock().unwrap().next(&self.journal);
            if event.is_some() || Instant::now() >= end {
                return event;
            }
            thread::sleep(Duration::from_millis(2));
        }
    }

    fn settle(&self) {
        self.state.lock().unwrap().settling = true;
    }

    fn stop(&mut self) {
        let state = self.state.get_mut().unwrap();
        if !mem::replace(&mut state.stopped, true) {
            self.journal.write(&format!("{} stopped", self.label));
        }
    }
}

impl Drop for FakeGames {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Plans whose games are fake.
#[derive(Clone)]
pub(crate) struct FakePlans {
    pub(crate) journal: Journal,
    pub(crate) steps: Vec<Step>,
    /// Whether the instance of the test is a server, or why the plan cannot run.
    pub(crate) is_server: Result<bool, TestFailure>,
    pub(crate) built: Result<(), TestFailure>,
    /// What each start of an instance that a test asks for does, by its name.
    /// An instance without steps cannot be built.
    pub(crate) instances: Vec<(&'static str, Vec<Step>)>,
    /// How long the build of an instance takes.
    pub(crate) instance_build: Duration,
}

impl FakePlans {
    /// Plans in which the test takes the place of a client.
    pub(crate) fn new(journal: &Journal, steps: &[Step]) -> Self {
        Self {
            journal: journal.clone(),
            steps: steps.to_vec(),
            is_server: Ok(false),
            built: Ok(()),
            instances: Vec::new(),
            instance_build: Duration::ZERO,
        }
    }
}

impl PlayPlans for FakePlans {
    fn is_server(&mut self, _: &str, _: &str) -> Result<bool, TestFailure> {
        self.is_server.clone()
    }

    fn build(&mut self, plan: &str, instance: &str, _: &AtomicBool) -> Result<StartGames, TestFailure> {
        self.journal.write(&format!("{plan} built without {instance}"));
        self.built.clone()?;
        Ok(FakeGames::starting(&self.journal, &self.steps))
    }

    fn build_instance(&mut self, spec: &TestInstanceSpec, _: &AtomicBool) -> Result<StartGames, TestFailure> {
        let name = spec.name.clone();
        let keys: Vec<&str> = spec.launch_values.keys().map(String::as_str).collect();
        self.journal.write(&format!("{name} built with [{}]", keys.join(", ")));
        let Some((_, steps)) = self.instances.iter().find(|(instance, _)| *instance == name) else {
            let message = format!("the project has no game for '{name}'");
            return Err(TestFailure::new(acacia_test::FailureKind::Setup, message));
        };
        thread::sleep(self.instance_build);
        let (journal, steps, role) = (self.journal.clone(), steps.clone(), spec.role);
        Ok(Box::new(move || {
            let games = vec![(name.clone(), role)];
            Ok(Box::new(FakeGames::labeled(&journal, &name, games, &steps)))
        }))
    }
}

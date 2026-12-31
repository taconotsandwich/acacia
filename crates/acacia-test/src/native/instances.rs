//! The games a test starts beside its own, as the test sees them: handles on
//! what the runner told of each one so far.

use std::{cell::RefCell, collections::BTreeMap, rc::Rc, time::Duration};

use super::{TestStep, context::CommandQueue};
use crate::{FailureKind, SourceLocation, TestCommand, TestFailure, TestInstanceEvent, TestInstanceRole};

/// What a test knows of one game beside it.
struct InstanceState {
    role: TestInstanceRole,
    /// Whether it was started and the test has not stopped it.
    running: bool,
    launch_values: BTreeMap<String, String>,
    logs: Vec<String>,
    /// The launch keys the test waits for.
    awaited: Vec<String>,
}

impl InstanceState {
    fn started(role: TestInstanceRole) -> Self {
        Self {
            role,
            running: true,
            launch_values: BTreeMap::new(),
            logs: Vec::new(),
            awaited: Vec::new(),
        }
    }
}

/// What a test knows of the games beside it.
#[derive(Default)]
struct Games {
    /// The newest game of each name.
    by_name: BTreeMap<String, InstanceState>,
    /// How many ends the test asked for and the runner has not told yet.
    stopping: usize,
}

/// The games beside a test. A handle shares them with the context.
#[derive(Clone, Default)]
pub(super) struct InstanceStates(Rc<RefCell<Games>>);

impl InstanceStates {
    /// Take note of a game the test starts. Refuses a name that a running one
    /// has.
    pub(super) fn start(&self, name: &str, role: TestInstanceRole) -> Result<(), TestFailure> {
        let states = &mut self.0.borrow_mut().by_name;
        if states.get(name).is_some_and(|state| state.running) {
            return Err(TestFailure::new(
                FailureKind::Script,
                format!("the instance '{name}' is running; stop it before another one takes its name"),
            ));
        }
        states.insert(name.to_owned(), InstanceState::started(role));
        Ok(())
    }

    pub(super) fn role(&self, name: &str) -> Option<TestInstanceRole> {
        self.0.borrow().by_name.get(name).map(|state| state.role)
    }

    /// Take what the runner told since the frame before.
    pub(super) fn deliver(&self, events: Vec<TestInstanceEvent>) {
        let mut games = self.0.borrow_mut();
        let Games {
            by_name: states,
            stopping,
        } = &mut *games;
        for event in events {
            match event {
                TestInstanceEvent::Started { name, role } => {
                    states.entry(name).or_insert_with(|| InstanceState::started(role));
                }
                TestInstanceEvent::Published { name, key, value } => {
                    if let Some(state) = states.get_mut(&name) {
                        state.awaited.retain(|awaited| *awaited != key);
                        state.launch_values.insert(key, value);
                    }
                }
                TestInstanceEvent::Line { name, text } => {
                    if let Some(state) = states.get_mut(&name) {
                        state.logs.push(text);
                    }
                }
                TestInstanceEvent::Stopped { .. } => *stopping = stopping.saturating_sub(1),
            }
        }
    }

    /// Whether the runner answered everything the test waits for.
    pub(super) fn settled(&self) -> bool {
        let games = self.0.borrow();
        games.stopping == 0 && games.by_name.values().all(|state| state.awaited.is_empty())
    }
}

/// A game beside a test: one the test started with
/// [`TestContext::spawn_instance`](super::TestContext::spawn_instance), or one
/// of its Play plan. It is a whole process, so the test reaches it through the
/// launch values it publishes and the lines it prints.
///
/// A handle names its game. After the game was stopped and another one took the
/// name, the handle tells of that one.
#[derive(Clone)]
pub struct TestInstance {
    name: String,
    states: InstanceStates,
    commands: CommandQueue,
}

impl TestInstance {
    pub(super) fn new(name: String, states: InstanceStates, commands: CommandQueue) -> Self {
        Self { name, states, commands }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn role(&self) -> TestInstanceRole {
        self.read(|state| state.role)
    }

    /// The value the game published for `key`, or `None` while it has
    /// published none.
    pub fn get_launch_value(&self, key: &str) -> Option<String> {
        self.read(|state| state.launch_values.get(key).cloned())
    }

    /// The lines the game printed so far, and those its runner said about it.
    pub fn logs(&self) -> Vec<String> {
        self.read(|state| state.logs.clone())
    }

    /// Wait until the game has published `key`, such as the address a server
    /// bound. Return the step from `resume`: the test goes on once
    /// [`get_launch_value`](Self::get_launch_value) has the value, and no frame
    /// runs until then. A game that has not published it within `timeout`, or
    /// ends first, fails the test.
    #[track_caller]
    pub fn wait_launch_value(&self, key: &str, timeout: Duration) -> TestStep {
        let waits = self.write(|state| {
            let waits = !state.launch_values.contains_key(key);
            if waits && !state.awaited.iter().any(|awaited| awaited == key) {
                state.awaited.push(key.to_owned());
            }
            waits
        });
        if waits {
            let caller = std::panic::Location::caller();
            self.commands.push(TestCommand::AwaitLaunchValue {
                name: self.name.clone(),
                key: key.to_owned(),
                timeout_ms: u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX),
                source: Some(SourceLocation {
                    file: caller.file().into(),
                    line: caller.line(),
                }),
            });
        }
        TestStep::WaitInstance
    }

    /// End the game. Return the step from `resume`: the test goes on once the
    /// game is gone. Its name is free at once, so the same `resume` may start
    /// another game with it, which is how a client leaves and joins again.
    /// A game that is not running is left alone.
    pub fn stop(&self) -> TestStep {
        let stops = self.write(|state| {
            state.awaited.clear();
            std::mem::replace(&mut state.running, false)
        });
        if stops {
            self.states.0.borrow_mut().stopping += 1;
            self.commands.push(TestCommand::StopInstance {
                name: self.name.clone(),
            });
        }
        TestStep::WaitInstance
    }

    fn read<T>(&self, read: impl FnOnce(&InstanceState) -> T) -> T {
        read(&self.states.0.borrow().by_name[&self.name])
    }

    fn write<T>(&self, write: impl FnOnce(&mut InstanceState) -> T) -> T {
        let mut games = self.states.0.borrow_mut();
        let state = games.by_name.get_mut(&self.name);
        write(state.expect("a handle names a game its test knows"))
    }
}

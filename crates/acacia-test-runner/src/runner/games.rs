//! The games beside a case, those of its Play plan and those the test starts
//! itself, from the start of the case to its end, and what they add to its log
//! and its failures.

use std::{
    collections::{BTreeMap, VecDeque},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use acacia_test::{FailureKind, TestFailure, TestInstanceEvent, TestLog};

use super::{case::CaseLog, instances::Instances, phase::Phase};
use crate::plan::{GameEvent, RunningGames, StartGames};

/// How many lines of a game its failure repeats.
const LAST_LINES: usize = 20;

/// How many events are taken between two frames, so a game that prints without
/// end cannot hold the test up.
const EVENTS_PER_FRAME: usize = 1024;

/// How long a cancelled case waits at most until it looks at the flag.
pub(super) const CANCELLATION_POLL: Duration = Duration::from_millis(100);

/// How long one set of games is waited for while another may have an event.
const SET_POLL: Duration = Duration::from_millis(2);

/// How long the end of a game that ended before the test is waited for. A game
/// whose streams stay open takes a second.
const SETTLE_TIMEOUT: Duration = Duration::from_secs(5);

/// The variables of the launch values `world.startup` and `instance.view`. A
/// test runs in its own world and is presented as its options say, not as its
/// plan does.
const TEST_DECIDES: [&str; 2] = ["ACACIA_WORLD_STARTUP", "ACACIA_INSTANCE_VIEW"];

/// Games that were started together and end together: the other games of a
/// plan, or one that the test started.
pub(super) struct GameSet {
    pub(super) running: Box<dyn RunningGames>,
    pub(super) names: Vec<String>,
    /// Whether the test started it, and so may stop it.
    pub(super) spawned: bool,
    /// Whether it answered the last [`RunningGames::settle`].
    settled: bool,
}

impl GameSet {
    pub(super) fn new(running: Box<dyn RunningGames>, names: Vec<String>, spawned: bool) -> Self {
        Self {
            running,
            names,
            spawned,
            settled: false,
        }
    }
}

/// The games beside a case, none for a test without a plan that starts none.
#[derive(Default)]
pub(super) struct CaseGames {
    pub(super) sets: Vec<GameSet>,
    pub(super) last_lines: BTreeMap<String, VecDeque<String>>,
    /// Why the test cannot go on: the end of a game that it needed, or what it
    /// asked of its instances and cannot have.
    pub(super) failure: Option<TestFailure>,
    /// The test is over, so the games may end.
    test_ended: bool,
    /// What the test asked of the games it started, and what it is told.
    pub(super) instances: Instances,
}

impl CaseGames {
    /// Start the games and wait for the environment of the test's worker.
    /// `None` when a game failed first.
    pub(super) fn start(
        &mut self,
        start: &StartGames,
        phase: &Phase,
        canceled: &AtomicBool,
        log: &mut CaseLog<'_>,
    ) -> Result<Option<BTreeMap<String, String>>, TestFailure> {
        let running = start()?;
        let games = running.games();
        for (name, role) in &games {
            let (name, role) = (name.clone(), *role);
            self.instances.tell(TestInstanceEvent::Started { name, role });
        }
        let names = games.into_iter().map(|(name, _)| name).collect();
        self.sets.push(GameSet::new(running, names, false));
        while self.failure.is_none() {
            let left = phase.deadline().saturating_duration_since(Instant::now());
            if canceled.load(Ordering::Acquire) || left.is_zero() {
                return Err(phase.failure("a launch value of the test was not published", canceled));
            }
            if let Some(GameEvent::Ready { mut environment }) = self.next_event(left.min(CANCELLATION_POLL), 0, log) {
                for variable in TEST_DECIDES {
                    environment.remove(variable);
                }
                return Ok(Some(environment));
            }
        }
        Ok(None)
    }

    /// Whether a game that the test needed has ended.
    pub(super) fn failed(&self) -> bool {
        self.failure.is_some()
    }

    /// Take what happened since the frame before `frame`.
    pub(super) fn take_events(&mut self, frame: u64, log: &mut CaseLog<'_>) {
        for _ in 0..EVENTS_PER_FRAME {
            if self.next_event(Duration::ZERO, frame, log).is_none() {
                return;
            }
        }
    }

    /// The test is over. A game that ended before still fails it, and none
    /// that ends from here on does.
    pub(super) fn end_test(&mut self, frame: u64, log: &mut CaseLog<'_>) {
        if self.test_ended {
            return;
        }
        for set in &mut self.sets {
            set.settled = false;
            set.running.settle();
        }
        let settled = Instant::now() + SETTLE_TIMEOUT;
        while self.failure.is_none() && Instant::now() < settled && !self.sets.iter().all(|set| set.settled) {
            self.next_event(CANCELLATION_POLL, frame, log);
        }
        self.test_ended = true;
    }

    /// End the games, and tell what they printed until then. The failure of the
    /// one that ended before the test, if one did.
    pub(super) fn stop(&mut self, frame: u64, log: &mut CaseLog<'_>) -> Option<TestFailure> {
        self.test_ended = true;
        while !self.sets.is_empty() {
            self.end_set(0, frame, log);
        }
        self.failure.take()
    }

    /// End the games of the set at `index`, and tell what they printed until
    /// then. Their end is no failure.
    pub(super) fn end_set(&mut self, index: usize, frame: u64, log: &mut CaseLog<'_>) {
        let mut set = self.sets.remove(index);
        set.running.stop();
        while let Some(event) = set.running.next_event(Duration::ZERO) {
            self.take(&event, false, frame, log);
        }
    }

    /// The next event of any set, after its line is logged or its failure is
    /// kept. Waits up to `wait` for one.
    pub(super) fn next_event(&mut self, wait: Duration, frame: u64, log: &mut CaseLog<'_>) -> Option<GameEvent> {
        let end = Instant::now() + wait;
        loop {
            let alone = self.sets.len() == 1;
            for index in 0..self.sets.len() {
                let left = end.saturating_duration_since(Instant::now());
                let wait = if alone { left } else { left.min(SET_POLL) };
                if let Some(event) = self.sets[index].running.next_event(wait) {
                    if let GameEvent::Settled = event {
                        self.sets[index].settled = true;
                    }
                    self.take(&event, !self.test_ended, frame, log);
                    return Some(event);
                }
            }
            if self.sets.is_empty() || Instant::now() >= end {
                return None;
            }
        }
    }

    /// Log the line of `event`, keep what it published for the test, and keep
    /// its failure if an end `fails` the test.
    fn take(&mut self, event: &GameEvent, fails: bool, frame: u64, log: &mut CaseLog<'_>) {
        match event {
            GameEvent::Line { instance, text } => {
                log.relay(TestLog {
                    frame,
                    level: "info".into(),
                    message: format!("[{instance}] {text}"),
                });
                let lines = self.last_lines.entry(instance.clone()).or_default();
                if lines.len() == LAST_LINES {
                    lines.pop_front();
                }
                lines.push_back(text.clone());
                self.instances.take_line(instance, text, frame, log);
            }
            GameEvent::Published { instance, key, value } => self.instances.take_published(instance, key, value),
            GameEvent::Ended { instance, message } if fails => {
                let message = self.with_last_lines(instance.as_deref(), message.clone());
                self.failure = Some(TestFailure::new(FailureKind::Infrastructure, message));
            }
            GameEvent::Ended { .. } | GameEvent::Ready { .. } | GameEvent::Settled => {}
        }
    }

    /// `message` and under it the last lines of `instance`, if it printed any.
    pub(super) fn with_last_lines(&self, instance: Option<&str>, mut message: String) -> String {
        if let Some(lines) = instance.and_then(|instance| self.last_lines.get(instance)) {
            message.push_str("\nits last lines:");
            for line in lines {
                message.push_str("\n  ");
                message.push_str(line);
            }
        }
        message
    }
}

#[cfg(test)]
#[path = "../tests/games.rs"]
mod tests;

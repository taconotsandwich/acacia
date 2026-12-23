//! The other games of a case's Play plan, from the start of the case to its
//! end, and what they add to its log and its failures.

use std::{
    collections::{BTreeMap, VecDeque},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use acacia_test::{FailureKind, TestFailure, TestLog};

use super::{case::CaseLog, phase::Phase};
use crate::plan::{GameEvent, RunningGames, StartGames};

/// How many lines of a game its failure repeats.
const LAST_LINES: usize = 20;

/// How many events are taken between two frames, so a game that prints without
/// end cannot hold the test up.
const EVENTS_PER_FRAME: usize = 1024;

/// How long a cancelled case waits at most until it looks at the flag.
const CANCELLATION_POLL: Duration = Duration::from_millis(100);

/// How long the end of a game that ended before the test is waited for. A game
/// whose streams stay open takes a second.
const SETTLE_TIMEOUT: Duration = Duration::from_secs(5);

/// The variables of the launch values `world.startup` and `instance.view`. A
/// test runs in its own world and is presented as its options say, not as its
/// plan does.
const TEST_DECIDES: [&str; 2] = ["ACACIA_WORLD_STARTUP", "ACACIA_INSTANCE_VIEW"];

/// The games beside a case, none for a test without a plan.
#[derive(Default)]
pub(super) struct CaseGames {
    running: Option<Box<dyn RunningGames>>,
    last_lines: BTreeMap<String, VecDeque<String>>,
    /// The end of a game that the test needed.
    failure: Option<TestFailure>,
    /// The test is over, so the games may end.
    test_ended: bool,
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
        self.running = Some(start()?);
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
        if let Some(running) = &self.running {
            running.settle();
            let settled = Instant::now() + SETTLE_TIMEOUT;
            while self.failure.is_none() && Instant::now() < settled {
                if let Some(GameEvent::Settled) = self.next_event(CANCELLATION_POLL, frame, log) {
                    break;
                }
            }
        }
        self.test_ended = true;
    }

    /// End the games, and tell what they printed until then. The failure of the
    /// one that ended before the test, if one did.
    pub(super) fn stop(&mut self, frame: u64, log: &mut CaseLog<'_>) -> Option<TestFailure> {
        self.test_ended = true;
        if let Some(running) = &mut self.running {
            running.stop();
            while self.next_event(Duration::ZERO, frame, log).is_some() {}
        }
        self.failure.take()
    }

    /// The next event, after its line is logged or its failure is kept.
    fn next_event(&mut self, wait: Duration, frame: u64, log: &mut CaseLog<'_>) -> Option<GameEvent> {
        let event = self.running.as_ref()?.next_event(wait)?;
        match &event {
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
            }
            GameEvent::Ended { instance, message } if !self.test_ended => {
                self.failure = Some(self.ended(instance.as_deref(), message));
            }
            GameEvent::Ended { .. } | GameEvent::Ready { .. } | GameEvent::Settled => {}
        }
        Some(event)
    }

    fn ended(&self, instance: Option<&str>, message: &str) -> TestFailure {
        let mut message = message.to_owned();
        if let Some(lines) = instance.and_then(|instance| self.last_lines.get(instance)) {
            message.push_str("\nits last lines:");
            for line in lines {
                message.push_str("\n  ");
                message.push_str(line);
            }
        }
        TestFailure::new(FailureKind::Infrastructure, message)
    }
}

#[cfg(test)]
#[path = "../tests/games.rs"]
mod tests;

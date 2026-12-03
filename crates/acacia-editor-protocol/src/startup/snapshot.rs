//! A start as the editor has reported it so far: the file the launcher reads.

use serde::{Deserialize, Serialize};

use super::{StartupEvent, StartupStep};

/// One step the start reached.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepRecord {
    pub step: StartupStep,
    pub detail: String,
    pub started_ms: u64,
    /// When the next step began or the verdict came; `None` while it runs.
    pub ended_ms: Option<u64>,
}

/// The latest item of the running step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartupItem {
    pub done: u64,
    pub total: Option<u64>,
    pub label: String,
}

/// How a start ended, as the editor saw it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StartupVerdict {
    Ready { at_ms: u64 },
    Failed { at_ms: u64, reason: String },
}

impl StartupVerdict {
    pub fn at_ms(&self) -> u64 {
        match self {
            Self::Ready { at_ms } | Self::Failed { at_ms, .. } => *at_ms,
        }
    }
}

/// How long one step of a start took.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepDuration {
    pub step: StartupStep,
    pub ms: u64,
}

/// Every step a start reached, the item it is on, and its verdict once there
/// is one. Times are milliseconds since the Unix epoch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartupSnapshot {
    /// The editor process reporting this start.
    pub pid: u32,
    pub steps: Vec<StepRecord>,
    pub item: Option<StartupItem>,
    /// When the editor last reported anything.
    pub updated_ms: u64,
    pub verdict: Option<StartupVerdict>,
}

impl StartupSnapshot {
    /// The start of the editor `pid`, before it reached any step.
    pub fn new(pid: u32, now_ms: u64) -> Self {
        Self {
            pid,
            steps: Vec::new(),
            item: None,
            updated_ms: now_ms,
            verdict: None,
        }
    }

    /// Take `event`, reported at `now_ms`, and say whether anything changed.
    /// Recovery may open a window after the project failed, so the first
    /// verdict is final and nothing changes after it.
    pub fn apply(&mut self, event: StartupEvent, now_ms: u64) -> bool {
        if self.verdict.is_some() {
            return false;
        }
        match event {
            StartupEvent::Step { step, detail } => match self.steps.last_mut() {
                Some(last) if last.step == step && last.ended_ms.is_none() => last.detail = detail,
                _ => {
                    self.end(now_ms);
                    self.item = None;
                    self.steps.push(StepRecord {
                        step,
                        detail,
                        started_ms: now_ms,
                        ended_ms: None,
                    });
                }
            },
            StartupEvent::Item { done, total, label } => {
                self.item = Some(StartupItem { done, total, label });
            }
            StartupEvent::Ready => {
                self.end(now_ms);
                self.item = None;
                self.verdict = Some(StartupVerdict::Ready { at_ms: now_ms });
            }
            StartupEvent::Failed { reason } => {
                self.end(now_ms);
                self.item = None;
                self.verdict = Some(StartupVerdict::Failed { at_ms: now_ms, reason });
            }
        }
        self.updated_ms = now_ms;
        true
    }

    /// The step under way: the last one, until it ends.
    pub fn running(&self) -> Option<&StepRecord> {
        self.steps.last().filter(|step| step.ended_ms.is_none())
    }

    /// Stop the clock of the running step at `at_ms`, as a verdict does. The
    /// launcher does this for a start that ended without one.
    pub fn end(&mut self, at_ms: u64) {
        if let Some(last) = self.steps.last_mut()
            && last.ended_ms.is_none()
        {
            last.ended_ms = Some(at_ms.max(last.started_ms));
        }
    }

    /// How long each step that ended took, in the order they ran.
    pub fn durations(&self) -> Vec<StepDuration> {
        self.steps
            .iter()
            .filter_map(|record| {
                record.ended_ms.map(|ended| StepDuration {
                    step: record.step,
                    ms: ended.saturating_sub(record.started_ms),
                })
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "../tests/startup/snapshot.rs"]
mod tests;

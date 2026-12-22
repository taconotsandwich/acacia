//! What the launcher knows about an editor opening a project: the editor's
//! snapshot of its start, and how the start ended.

use std::time::Duration;

use acacia_editor_protocol::startup::snapshot::{StartupItem, StartupSnapshot, StartupVerdict, StepDuration};
use acacia_editor_protocol::startup::{StartupFiles, StartupStep};

/// How a start the launcher followed ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpeningOutcome {
    /// The project is open in the editor.
    Ready,
    /// The editor reported that the project did not open. It may still be
    /// on screen, showing why.
    Failed { reason: String },
    /// This launcher stopped the editor before the start ended.
    Cancelled,
    /// The editor exited before it said how the start ended. `status` is its
    /// exit code or signal when the launcher started it, `during` the step it
    /// was on, `None` before it reported one, and `log_tail` the last lines
    /// of its log.
    Exited {
        status: Option<String>,
        during: Option<StartupStep>,
        log_tail: Vec<String>,
    },
    /// The editor could not be started.
    NotStarted { reason: String },
    /// The editor runs, but its start cannot be followed.
    Unfollowable { reason: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepState {
    Pending,
    Running,
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepProgress {
    pub step: StartupStep,
    pub state: StepState,
    /// What the step is working on, or empty.
    pub detail: String,
    /// When the step began and ended, in milliseconds since the Unix epoch.
    /// A step the editor never reported has neither.
    pub started_ms: Option<u64>,
    pub ended_ms: Option<u64>,
}

/// An editor start the launcher follows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpeningProgress {
    /// The editor's latest snapshot of its start, `None` until it wrote one.
    pub snapshot: Option<StartupSnapshot>,
    /// When this launcher started the editor, or began to follow it.
    pub spawned_ms: u64,
    /// Whether this launcher started the editor, and so can stop it.
    pub cancellable: bool,
    /// How the start ended, once it has.
    pub outcome: Option<OpeningOutcome>,
    /// Why the snapshot has not been readable for a while.
    pub read_error: Option<String>,
    /// Whether the editor has exited.
    pub exited: bool,
}

impl OpeningProgress {
    pub fn new(cancellable: bool, spawned_ms: u64) -> Self {
        Self {
            snapshot: None,
            spawned_ms,
            cancellable,
            outcome: None,
            read_error: None,
            exited: false,
        }
    }

    /// A start that ended before the editor ran.
    pub fn not_started(reason: String, now_ms: u64) -> Self {
        Self {
            outcome: Some(OpeningOutcome::NotStarted { reason }),
            exited: true,
            ..Self::new(false, now_ms)
        }
    }

    /// Every step of a start, in order. A step the editor went past without
    /// reporting is done. Until the editor writes its first snapshot, the
    /// boot step runs from the time the launcher started it. The step the
    /// start ended on takes the outcome, and an opened project has every
    /// step done.
    pub fn steps(&self) -> Vec<StepProgress> {
        let mut steps: Vec<StepProgress> = StartupStep::ALL
            .into_iter()
            .map(|step| StepProgress {
                step,
                state: StepState::Pending,
                detail: String::new(),
                started_ms: None,
                ended_ms: None,
            })
            .collect();
        let records = self.snapshot.as_ref().map_or(&[][..], |snapshot| &snapshot.steps[..]);
        let last = match records.last() {
            Some(last) => position(last.step),
            None if matches!(self.outcome, Some(OpeningOutcome::NotStarted { .. })) => {
                return steps;
            }
            None => {
                steps[0].state = StepState::Running;
                steps[0].started_ms = Some(self.spawned_ms);
                0
            }
        };
        for step in &mut steps[..last] {
            step.state = StepState::Done;
        }
        for record in records {
            let step = &mut steps[position(record.step)];
            step.state = if record.ended_ms.is_some() {
                StepState::Done
            } else {
                StepState::Running
            };
            step.detail.clone_from(&record.detail);
            step.started_ms = Some(record.started_ms);
            step.ended_ms = record.ended_ms;
        }
        let ended = match (self.verdict(), &self.outcome) {
            (Some(StartupVerdict::Ready { .. }), _) | (None, Some(OpeningOutcome::Ready)) => {
                for step in &mut steps {
                    step.state = StepState::Done;
                }
                return steps;
            }
            (Some(StartupVerdict::Failed { .. }), _) => StepState::Failed,
            (None, Some(OpeningOutcome::Cancelled)) => StepState::Cancelled,
            (None, Some(_)) => StepState::Failed,
            (None, None) => return steps,
        };
        steps[last].state = ended;
        steps
    }

    /// The step under way, if the start has not ended.
    pub fn running(&self) -> Option<StepProgress> {
        self.steps().into_iter().find(|step| step.state == StepState::Running)
    }

    /// The item the running step reported last.
    pub fn item(&self) -> Option<&StartupItem> {
        if self.outcome.is_some() {
            return None;
        }
        self.snapshot.as_ref()?.item.as_ref()
    }

    /// When the editor last reported anything, or when the launcher started
    /// it before it did.
    pub fn updated_ms(&self) -> u64 {
        self.snapshot
            .as_ref()
            .map_or(self.spawned_ms, |snapshot| snapshot.updated_ms)
    }

    /// How long the start has taken at `now_ms`: from the first sign of it,
    /// the launcher starting the editor or the editor's first step, until it
    /// ended or `now_ms`.
    pub fn elapsed_ms(&self, now_ms: u64) -> u64 {
        let first_step = self
            .snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.steps.first())
            .map_or(self.spawned_ms, |step| step.started_ms);
        let start = self.spawned_ms.min(first_step);
        let end = self
            .verdict()
            .map(StartupVerdict::at_ms)
            .or_else(|| self.ended_ms())
            .unwrap_or(now_ms);
        end.saturating_sub(start)
    }

    fn verdict(&self) -> Option<&StartupVerdict> {
        self.snapshot.as_ref()?.verdict.as_ref()
    }

    /// When a start that ended without a verdict stopped its clock.
    fn ended_ms(&self) -> Option<u64> {
        self.outcome.as_ref()?;
        let snapshot = self.snapshot.as_ref()?;
        snapshot.steps.last()?.ended_ms
    }
}

/// How long each step took the last time the project opened, as its editor
/// kept it. None when it never opened, or that cannot be read.
pub(crate) fn read_history(files: &StartupFiles) -> Vec<StepDuration> {
    files
        .read_last()
        .ok()
        .flatten()
        .map(|snapshot| snapshot.durations())
        .unwrap_or_default()
}

/// How the time a start has taken compares with the last start that opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Remaining {
    /// About this long left.
    Left(Duration),
    /// This much longer than the last start took, so far.
    Over(Duration),
}

/// How the start in `progress` compares at `now_ms` with the last one, whose
/// steps took `history`. Without a last start there is nothing to compare.
pub fn remaining(progress: &OpeningProgress, history: &[StepDuration], now_ms: u64) -> Option<Remaining> {
    let last: u64 = history.iter().map(|step| step.ms).sum();
    if last == 0 {
        return None;
    }
    let elapsed = progress.elapsed_ms(now_ms);
    Some(if elapsed <= last {
        Remaining::Left(Duration::from_millis(last - elapsed))
    } else {
        Remaining::Over(Duration::from_millis(elapsed - last))
    })
}

/// How far the start in `progress` has got at `now_ms`, from 0 to 1. A
/// project opened before weighs each step by how long it took then, in
/// `history`; without that every step weighs the same. The running step
/// fills by its items when it counts them, and otherwise by its time against
/// the last start, waiting at its end when it takes longer.
pub fn progress_fraction(progress: &OpeningProgress, history: &[StepDuration], now_ms: u64) -> f32 {
    let timed = history.iter().any(|last| last.ms > 0);
    let weight = |step: StartupStep| {
        if timed {
            history
                .iter()
                .find(|last| last.step == step)
                .map_or(0.0, |last| last.ms as f64)
        } else {
            1.0
        }
    };
    let (mut total, mut done) = (0.0, 0.0);
    for step in progress.steps() {
        let weight = weight(step.step);
        total += weight;
        match step.state {
            StepState::Done => done += weight,
            StepState::Running => {
                done += weight * running_share(progress, &step, timed.then_some(weight), now_ms).unwrap_or(0.0);
            }
            // The start ended on this step, or has not reached it.
            StepState::Pending | StepState::Failed | StepState::Cancelled => {}
        }
    }
    let fraction = if total > 0.0 { done / total } else { 0.0 };
    fraction.clamp(0.0, 1.0) as f32
}

/// How far the running step of `progress` has got at `now_ms`, from 0 to 1:
/// by its items when it counts them, and otherwise by its time against the
/// last start, in `history`. `None` when it can tell neither, or no step runs.
pub fn step_fraction(progress: &OpeningProgress, history: &[StepDuration], now_ms: u64) -> Option<f32> {
    let step = progress.running()?;
    let expected = history
        .iter()
        .find(|last| last.step == step.step)
        .map(|last| last.ms as f64);
    running_share(progress, &step, expected, now_ms).map(|share| share as f32)
}

/// How much of the running `step` is done, from 0 to 1, when it can tell.
fn running_share(
    progress: &OpeningProgress,
    step: &StepProgress,
    expected_ms: Option<f64>,
    now_ms: u64,
) -> Option<f64> {
    if let Some(StartupItem {
        done,
        total: Some(total),
        ..
    }) = progress.item()
        && *total > 0
    {
        return Some((*done as f64 / *total as f64).min(1.0));
    }
    match (expected_ms, step.started_ms) {
        (Some(expected), Some(started)) if expected > 0.0 => {
            Some((now_ms.saturating_sub(started) as f64 / expected).min(1.0))
        }
        _ => None,
    }
}

fn position(step: StartupStep) -> usize {
    StartupStep::ALL
        .iter()
        .position(|candidate| *candidate == step)
        .expect("every step is in StartupStep::ALL")
}

#[cfg(test)]
#[path = "../tests/launch/progress/mod.rs"]
mod tests;

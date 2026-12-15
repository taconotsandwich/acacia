//! What the launcher shows while an editor opens a project: every step of the
//! start, how far it has got, how long it has taken, and how it ended when it
//! did not open.

use acacia_editor_protocol::startup::StartupStep;
use acacia_editor_protocol::startup::snapshot::StepDuration;

use crate::launch::progress::{
    OpeningOutcome, OpeningProgress, Remaining, StepProgress, StepState, progress_fraction, remaining, step_fraction,
};

/// How long the editor can go without a report before the panel says so.
const QUIET_AFTER_MS: u64 = 10_000;

/// The heaviest a step's segment of the bar weighs, against the lightest's 1.
pub const MAX_WEIGHT: u8 = 12;

/// The progress panel for one start.
#[derive(Debug, Clone, PartialEq)]
pub struct OpeningPanel {
    /// "Opening <project>" while the start is under way, or what went wrong.
    pub heading: String,
    /// How long the start has taken, or took until it ended, in milliseconds.
    pub elapsed_ms: u64,
    /// How far the whole start has got, from 0 to 1.
    pub overall: f32,
    /// One segment of the bar per step, in the order of [`StartupStep::ALL`].
    pub segments: Vec<Segment>,
    /// The step the start is on, and how long it should still take.
    pub summary: String,
    /// The step under way, while there is one.
    pub current: Option<CurrentStep>,
    /// One row per step, in the order of [`StartupStep::ALL`].
    pub steps: Vec<StepRow>,
    /// How long the editor has been quiet, once that is long enough to tell.
    pub quiet: Option<String>,
    /// How the start failed, once it has.
    pub failure: Option<Failure>,
    /// Whether this launcher started the editor and can cancel the start.
    pub cancellable: bool,
    /// Whether the start is under way in an editor an earlier launcher
    /// started, which this one cannot cancel.
    pub attached: bool,
    /// Whether the editor started at all. A start that failed before it did
    /// has no steps, bar or time to show, only why.
    pub started: bool,
    /// The project row's line under its name: the running step, its place
    /// among the steps and its count, or what went wrong.
    pub row: String,
    /// How long ago the editor last reported, for the status bar.
    pub updated: String,
}

/// One step's share of the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment {
    /// From 1 to [`MAX_WEIGHT`], by how long the step took the last time.
    pub weight: u8,
    pub state: StepState,
}

/// Item progress for a step that counts completed items out of a total.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemCount {
    pub done: u64,
    pub total: u64,
}

impl ItemCount {
    /// Format as `"done / total"` with thousands grouped.
    pub fn display(self) -> String {
        format!("{} / {}", grouped(self.done), grouped(self.total))
    }
}

/// The step under way.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CurrentStep {
    pub title: &'static str,
    /// What the step said it is doing, or empty.
    pub detail: String,
    /// How many items it has done, out of how many, or `None` when it counts
    /// none.
    pub count: Option<ItemCount>,
    /// The item it works on, or empty.
    pub item: String,
    /// How far it has got, when it can tell.
    pub fraction: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepRow {
    pub title: &'static str,
    pub state: StepState,
    /// How long the step took, or has taken so far, in milliseconds; `None`
    /// before it began.
    pub elapsed_ms: Option<u64>,
}

/// How a start that did not open went wrong, and what can be done about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// Why, as the editor or the launcher said; empty when nothing did.
    pub reason: String,
    /// The step it failed at, by its number.
    pub at: Option<String>,
    /// The last lines of the editor's log, when it exited.
    pub log_tail: String,
    /// Whether the editor still runs and this launcher can stop it.
    pub stop_editor: bool,
    /// Why the project cannot be opened again yet, when it cannot.
    pub retry_blocked: Option<&'static str>,
}

pub fn step_title(step: StartupStep) -> &'static str {
    match step {
        StartupStep::Boot => "Start editor",
        StartupStep::Packages => "Check packages",
        StartupStep::Project => "Open project",
        StartupStep::Import => "Import assets",
        StartupStep::World => "Load world",
        StartupStep::Renderers => "Start renderers",
        StartupStep::Extensions => "Load editor extensions",
        StartupStep::Layout => "Restore layout",
        StartupStep::Window => "Show window",
    }
}

/// Whether the launcher shows the start in `progress`: while it is under
/// way, and after it went wrong, so the reason stays on screen. A project
/// that opened moves to Running, and a cancelled start closes.
pub fn shows_opening(progress: &OpeningProgress) -> bool {
    !matches!(
        progress.outcome,
        Some(OpeningOutcome::Ready | OpeningOutcome::Cancelled)
    )
}

/// The panel for the start of the editor opening the project `name` in
/// `progress` at `now_ms`, weighed by the project's last start in `history`.
pub fn opening_panel(name: &str, progress: &OpeningProgress, history: &[StepDuration], now_ms: u64) -> OpeningPanel {
    let under_way = progress.outcome.is_none();
    let steps = progress.steps();
    let count = StartupStep::ALL.len();
    let running = steps.iter().position(|step| step.state == StepState::Running);
    let current = running.map(|index| current_step(progress, &steps[index], history, now_ms));
    let summary = match steps
        .iter()
        .position(|step| matches!(step.state, StepState::Running | StepState::Pending))
    {
        Some(index) if under_way => {
            let step = format!("Step {} of {count}", index + 1);
            match remaining(progress, history, now_ms) {
                // Up to the second, so the last second reads 0:01, not 0:00.
                Some(Remaining::Left(left)) => {
                    format!(
                        "{step} · about {} left from the last open",
                        clock(millis(left).next_multiple_of(1000))
                    )
                }
                Some(Remaining::Over(over)) => {
                    format!("{step} · taking longer than last time (+{})", clock(millis(over)))
                }
                None => step,
            }
        }
        _ => String::new(),
    };
    let failure = progress
        .outcome
        .as_ref()
        .and_then(|outcome| failure(progress, &steps, outcome));
    let row = match (running.zip(current.as_ref()), &progress.outcome) {
        (Some((index, current)), None) => {
            let step = format!("Step {}/{count} · {}", index + 1, current.title);
            match current.count {
                None => step,
                Some(count) => format!("{step} {}", count.display()),
            }
        }
        (None, None) => "Starting the editor".to_string(),
        (_, Some(outcome)) => failed_heading(progress, outcome),
    };
    let quiet = now_ms.saturating_sub(progress.updated_ms());
    OpeningPanel {
        heading: match &progress.outcome {
            None => format!("Opening {name}"),
            Some(outcome) => failed_heading(progress, outcome),
        },
        elapsed_ms: progress.elapsed_ms(now_ms),
        overall: progress_fraction(progress, history, now_ms),
        segments: segments(&steps, history),
        summary,
        current,
        steps: steps
            .iter()
            .map(|step| StepRow {
                title: step_title(step.step),
                state: step.state,
                elapsed_ms: step
                    .started_ms
                    .map(|started| step.ended_ms.unwrap_or(now_ms).saturating_sub(started)),
            })
            .collect(),
        quiet: (under_way && quiet >= QUIET_AFTER_MS)
            .then(|| format!("No update from the editor for {}", clock(quiet))),
        failure,
        cancellable: under_way && progress.cancellable,
        attached: under_way && !progress.cancellable,
        started: !matches!(progress.outcome, Some(OpeningOutcome::NotStarted { .. })),
        row,
        updated: format!("last update {} ago", duration(quiet)),
    }
}

fn current_step(progress: &OpeningProgress, step: &StepProgress, history: &[StepDuration], now_ms: u64) -> CurrentStep {
    let item = progress.item();
    CurrentStep {
        title: step_title(step.step),
        detail: step.detail.clone(),
        count: item.and_then(|item| {
            Some(ItemCount {
                done: item.done,
                total: item.total?,
            })
        }),
        item: item.map(|item| item.label.clone()).unwrap_or_default(),
        fraction: step_fraction(progress, history, now_ms),
    }
}

/// The bar's segments: each step weighs what it took the last time against
/// the longest step then, and every step the same without a last time.
fn segments(steps: &[StepProgress], history: &[StepDuration]) -> Vec<Segment> {
    let longest = history.iter().map(|last| last.ms).max().unwrap_or(0);
    steps
        .iter()
        .map(|step| {
            let took = history
                .iter()
                .find(|last| last.step == step.step)
                .map_or(0, |last| last.ms);
            let weight = if longest == 0 {
                1
            } else {
                took.saturating_mul(u64::from(MAX_WEIGHT))
                    .div_ceil(longest)
                    .clamp(1, u64::from(MAX_WEIGHT)) as u8
            };
            Segment {
                weight,
                state: step.state,
            }
        })
        .collect()
}

/// What went wrong with a start that ended as `outcome`, in a few words.
fn failed_heading(progress: &OpeningProgress, outcome: &OpeningOutcome) -> String {
    match outcome {
        OpeningOutcome::Ready => "Opened".to_string(),
        OpeningOutcome::Cancelled => "Cancelled".to_string(),
        OpeningOutcome::NotStarted { .. } => "Couldn't start the editor".to_string(),
        OpeningOutcome::Failed { .. } => "The project did not open".to_string(),
        OpeningOutcome::Unfollowable { .. } => "Can't follow this start".to_string(),
        OpeningOutcome::Exited { status, during, .. } => {
            let mut heading = "Editor exited".to_string();
            if let Some(status) = status {
                heading.push_str(&format!(" ({status})"));
            }
            match during {
                Some(step) => heading.push_str(&format!(" during {}", step_title(*step))),
                None if progress.snapshot.is_none() => heading.push_str(" before it reported"),
                None => {}
            }
            heading
        }
    }
}

fn failure(progress: &OpeningProgress, steps: &[StepProgress], outcome: &OpeningOutcome) -> Option<Failure> {
    let (reason, log_tail) = match outcome {
        OpeningOutcome::Ready | OpeningOutcome::Cancelled => return None,
        OpeningOutcome::Failed { reason }
        | OpeningOutcome::NotStarted { reason }
        | OpeningOutcome::Unfollowable { reason } => (reason.clone(), String::new()),
        OpeningOutcome::Exited { log_tail, .. } => (String::new(), log_tail.join("\n")),
    };
    let count = StartupStep::ALL.len();
    let running = !progress.exited;
    Some(Failure {
        reason,
        at: steps
            .iter()
            .position(|step| step.state == StepState::Failed)
            .map(|index| {
                format!(
                    "Failed at step {} of {count}: {}",
                    index + 1,
                    step_title(steps[index].step)
                )
            }),
        log_tail,
        stop_editor: running && progress.cancellable,
        retry_blocked: running.then_some("The editor of this start is still running"),
    })
}

/// `ms` as minutes and seconds, with hours once there are any.
pub fn clock(ms: u64) -> String {
    let seconds = ms / 1000;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// `ms` in seconds to a tenth under a minute, and on the clock past it.
pub fn duration(ms: u64) -> String {
    if ms < 60_000 {
        format!("{}.{}s", ms / 1000, ms % 1000 / 100)
    } else {
        clock(ms)
    }
}

/// `count` with its thousands apart, as in 5,120.
fn grouped(count: u64) -> String {
    let digits = count.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

fn millis(duration: std::time::Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
#[path = "../tests/presentation/opening.rs"]
mod tests;

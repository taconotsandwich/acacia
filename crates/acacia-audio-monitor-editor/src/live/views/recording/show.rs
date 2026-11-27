//! A recording as the document shows it. Only a capture that replayed the same
//! twice is ever called exact.

use std::fmt::Write;

use super::file::LooksFile;
use super::replay::{Pass, Reading};
use crate::live::views::analysis::Units;
use crate::live::views::profiler::bytes;

/// The most rows of looks shown.
pub const MAX_ROWS: usize = 32;

/// What the recording is worth: the first thing anyone must read.
pub fn verdict_text(file: &str, reading: &Reading) -> String {
    match reading {
        Reading::Opening => format!("Opening {file}."),
        Reading::Failed(reason) => format!("{file}: {reason}"),
        Reading::Looks(_) => format!(
            "{file}: observation only, not an exact replay. It holds what the game reported, not what it did."
        ),
        Reading::Incomplete { problems, .. } => format!(
            "{file}: incomplete, so it cannot replay exactly.\n{}",
            problems.join("\n")
        ),
        Reading::Replaying {
            pass,
            seconds,
            total_seconds,
            ..
        } => format!(
            "{file}: replaying to prove it, {seconds:.2} s of {total_seconds:.2} s, pass {pass} of 2."
        ),
        Reading::Exact { pass, .. } => format!(
            "{file}: exact replay. {:.2} s came out the same twice, sample for sample. {}",
            seconds(pass),
            levels(pass)
        ),
        Reading::Differs { first, second, .. } => format!(
            "{file}: not exact. Two replays of it differ. First {}; second {}.",
            levels(first),
            levels(second)
        ),
        Reading::ReplayFailed { seconds, error, .. } => {
            format!("{file}: not exact. The replay stopped at {seconds:.2} s: {error}")
        }
    }
}

fn seconds(pass: &Pass) -> f64 {
    pass.frames as f64 / f64::from(pass.sample_rate.max(1))
}

fn levels(pass: &Pass) -> String {
    format!(
        "Peak {}, RMS {}",
        Units::Decibels.level(pass.peak),
        Units::Decibels.level(pass.rms)
    )
}

/// The figures under the verdict.
pub fn detail_text(reading: &Reading) -> String {
    match reading {
        Reading::Opening | Reading::Failed(_) => String::new(),
        Reading::Looks(looks) => looks_text(looks),
        Reading::Incomplete { about, .. }
        | Reading::Replaying { about, .. }
        | Reading::Exact { about, .. }
        | Reading::Differs { about, .. }
        | Reading::ReplayFailed { about, .. } => about.clone(),
    }
}

/// The looks' most telling figures, then rows spread evenly along them.
pub fn looks_text(file: &LooksFile) -> String {
    let looks = &file.looks;
    let (Some(first), Some(last)) = (looks.first(), looks.last()) else {
        return "No looks at the game.".to_owned();
    };
    let highest = looks
        .iter()
        .max_by(|one, other| one.render_max_percent.total_cmp(&other.render_max_percent))
        .unwrap_or(first);
    let most_voices = looks.iter().map(|look| look.voices).max().unwrap_or(0);
    let most_memory = looks
        .iter()
        .map(|look| look.resident_bytes)
        .max()
        .unwrap_or(0);
    let mut text = format!(
        "{} looks over {:.2} s. Render {:.1}% at most, at {:.2} s. {most_voices} voices at most. Samples {} at most.\nAcross them: starved {} times on output and {} on streams, {} deadlines missed, {} voices refused, {} commands dropped.",
        looks.len(),
        last.seconds - first.seconds,
        highest.render_max_percent,
        highest.seconds,
        bytes(most_memory),
        last.output_starvations
            .saturating_sub(first.output_starvations),
        last.stream_starvations
            .saturating_sub(first.stream_starvations),
        last.deadline_misses.saturating_sub(first.deadline_misses),
        last.voices_rejected.saturating_sub(first.voices_rejected),
        last.commands_dropped.saturating_sub(first.commands_dropped),
    );
    if file.missed != 0 {
        let _ = write!(text, "\nLooks missed: {}.", file.missed);
    }
    if file.restarts != 0 {
        let _ = write!(
            text,
            "\nThe game's audio restarted {} times, and its counts began again.",
            file.restarts
        );
    }
    if file.cut_short {
        let _ = write!(text, "\nIt ended at the most it can hold.");
    }
    let step = looks.len().div_ceil(MAX_ROWS);
    for look in looks.iter().step_by(step) {
        let _ = write!(
            text,
            "\nAt {:.2} s: {} voices, {} events, render {:.1}%, at most {:.1}%, Master peak {:.3}",
            look.seconds,
            look.voices,
            look.events,
            look.render_avg_percent,
            look.render_max_percent,
            look.master_peak,
        );
    }
    text
}

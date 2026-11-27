//! The profiler view: the newest look at the game's audio, what has gone wrong
//! since the view began watching, and the one object it was asked to follow.

use std::sync::Arc;
use std::time::{Duration, Instant};

use acacia_audio::{AudioInspection, VoiceId};

use super::show::{
    banks_text, block_budget_micros, bus_row, buses_text, effects_text, events_text, memory_text,
    render_text, summary_text, voice_row, voices_text,
};
use crate::live::views::{LiveSource, status_line};
use acacia_audio_session_editor::live::{LiveObservation, LiveStatus};

/// How long a look may age before the view says how old it is.
pub const LOOK_AGED_AFTER: Duration = Duration::from_secs(1);

/// Everything that only counts up while one runtime lasts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Trouble {
    output_starvations: u64,
    output_underrun_frames: u64,
    stream_starvations: u64,
    stream_underrun_frames: u64,
    deadline_misses: u64,
    voices_rejected: u64,
    scheduled_rejected: u64,
    commands_dropped: u64,
    reclaim_overflow: u64,
}

impl Trouble {
    fn of(snapshot: &AudioInspection) -> Self {
        let diagnostics = &snapshot.diagnostics;
        Self {
            output_starvations: diagnostics.output_starvations,
            output_underrun_frames: diagnostics.output_underrun_frames,
            stream_starvations: diagnostics.stream_starvations,
            stream_underrun_frames: diagnostics.stream_underrun_frames,
            deadline_misses: diagnostics.callback_deadline_misses,
            voices_rejected: diagnostics.voices_rejected,
            scheduled_rejected: diagnostics.scheduled_rejected,
            commands_dropped: diagnostics.commands_dropped,
            reclaim_overflow: diagnostics.reclaim_overflow,
        }
    }

    fn lines(&self, since: &Self) -> String {
        let row = |what: &str, total: u64, then: u64| {
            format!(
                "{what}: {total}, {} while watching",
                total.saturating_sub(then)
            )
        };
        [
            row(
                "Output starved",
                self.output_starvations,
                since.output_starvations,
            ),
            row(
                "Output frames missed",
                self.output_underrun_frames,
                since.output_underrun_frames,
            ),
            row(
                "Streams starved",
                self.stream_starvations,
                since.stream_starvations,
            ),
            row(
                "Stream frames missed",
                self.stream_underrun_frames,
                since.stream_underrun_frames,
            ),
            row(
                "Deadlines missed",
                self.deadline_misses,
                since.deadline_misses,
            ),
            row(
                "Voices refused",
                self.voices_rejected,
                since.voices_rejected,
            ),
            row(
                "Scheduled refused",
                self.scheduled_rejected,
                since.scheduled_rejected,
            ),
            row(
                "Commands dropped",
                self.commands_dropped,
                since.commands_dropped,
            ),
            row(
                "Reclaim overflowed",
                self.reclaim_overflow,
                since.reclaim_overflow,
            ),
        ]
        .join("\n")
    }
}

/// The object the follow box names: a voice's number, a bus's path or an event's
/// name. What it last read stays, for when the object has gone.
#[derive(Clone, Debug, Default)]
struct Follow {
    typed: String,
    last: Option<String>,
    /// What it last read belongs to a runtime that has restarted.
    from_before_restart: bool,
}

/// What the document shows, one value per binding.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProfilerText {
    pub status: String,
    pub summary: String,
    pub render: String,
    pub trouble: String,
    pub memory: String,
    pub followed: String,
    pub voices: String,
    pub events: String,
    pub buses: String,
    pub effects: String,
    pub banks: String,
}

/// The state of the profiler window.
#[derive(Debug, Default)]
pub struct ProfilerView {
    status: Option<LiveStatus>,
    seen: Option<Arc<LiveObservation>>,
    baseline: Trouble,
    restarts: u32,
    follow: Follow,
}

impl ProfilerView {
    /// Follow the object `typed` names.
    pub fn follow(&mut self, typed: &str) {
        self.follow = Follow {
            typed: typed.trim().to_owned(),
            ..Default::default()
        };
        self.note_followed();
    }

    /// Take in what has happened. Costs nothing without news.
    pub fn update(&mut self, source: &impl LiveSource) {
        self.status = source.status();
        if self.status.is_none() {
            self.seen = None;
            self.restarts = 0;
            self.follow.last = None;
            return;
        }
        let Some(seen) = source.observation() else {
            return;
        };
        match &self.seen {
            None => self.baseline = Trouble::of(&seen.snapshot),
            Some(held) if held.runtime != seen.runtime => {
                self.restarts += 1;
                self.baseline = Trouble::default();
                self.follow.from_before_restart = self.follow.last.is_some();
            }
            Some(held) if seen.sequence <= held.sequence => return,
            Some(_) => {}
        }
        self.seen = Some(seen);
        self.note_followed();
    }

    /// Keep what the followed object read while it is there to read.
    fn note_followed(&mut self) {
        let row = self
            .seen
            .as_deref()
            .and_then(|seen| followed_row(&seen.snapshot, &self.follow.typed));
        if let Some(row) = row {
            self.follow.last = Some(row);
            self.follow.from_before_restart = false;
        }
    }

    /// The restarts seen while watching this game.
    pub fn restarts(&self) -> u32 {
        self.restarts
    }

    /// What to show now.
    pub fn text(&self, now: Instant) -> ProfilerText {
        let seen = self.seen.as_deref();
        let mut text = ProfilerText {
            status: status_line(self.status.as_ref(), seen.is_some()),
            ..Default::default()
        };
        let Some(seen) = seen else {
            return text;
        };
        let aged = now.saturating_duration_since(seen.received_at);
        if aged >= LOOK_AGED_AFTER {
            text.status = format!("{} Last look {:.1} s ago.", text.status, aged.as_secs_f32());
        }
        if self.restarts > 0 {
            text.status = format!(
                "{} The game's audio restarted {} times while watching; counts begin again with it.",
                text.status, self.restarts
            );
        }
        let snapshot = &seen.snapshot;
        let budget = block_budget_micros(&snapshot.diagnostics);
        text.summary = summary_text(snapshot);
        text.render = render_text(&snapshot.diagnostics);
        text.trouble = Trouble::of(snapshot).lines(&self.baseline);
        text.memory = memory_text(snapshot);
        text.followed = self.followed_text(snapshot);
        text.voices = voices_text(snapshot, budget);
        text.events = events_text(snapshot);
        text.buses = buses_text(snapshot, budget);
        text.effects = effects_text(snapshot, budget);
        text.banks = banks_text(snapshot);
        text
    }

    fn followed_text(&self, snapshot: &AudioInspection) -> String {
        let typed = &self.follow.typed;
        if typed.is_empty() {
            return String::new();
        }
        if let Some(row) = followed_row(snapshot, typed) {
            return row;
        }
        match &self.follow.last {
            None => format!("The game has no {typed}."),
            Some(last) if self.follow.from_before_restart => {
                format!("{typed} was in the game's audio before it restarted. Last read: {last}")
            }
            Some(last) => format!("{typed} has gone. Last read: {last}"),
        }
    }
}

/// How the object reads now, if it is there.
fn followed_row(snapshot: &AudioInspection, typed: &str) -> Option<String> {
    if typed.is_empty() {
        return None;
    }
    let budget = block_budget_micros(&snapshot.diagnostics);
    if let Ok(voice) = typed.parse().map(VoiceId) {
        return snapshot
            .voices
            .iter()
            .find(|row| row.id == voice)
            .map(|row| voice_row(snapshot, row, budget));
    }
    if let Some(bus) = snapshot.buses.iter().find(|bus| bus.path == typed) {
        return Some(bus_row(bus, budget));
    }
    let events = snapshot.events.as_ref()?;
    let event = events.instances.iter().find(|event| event.name == typed)?;
    Some(format!(
        "Event {} {}: {:?}, {} voices",
        event.id.0,
        event.name,
        event.state,
        event.voices.len(),
    ))
}

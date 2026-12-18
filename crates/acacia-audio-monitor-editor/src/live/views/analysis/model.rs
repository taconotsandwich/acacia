//! The analysis view: which bus or clip to read, how, and what it reads.
//!
//! A game's bus reads through the link, a clip on a thread of its own. What the
//! view shows always comes from the analyzers: nothing here measures anything.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use acacia_audio::{
    AudioBusInspection, AudioSpectrumOptions, AudioSpectrumWindow, BusAnalysisInspection, BusId, LoudnessInspection,
    SpectrumInspection,
};
use serde_json::json;

use super::clip::{ClipReading, ClipRun};
use super::show::{Units, graph_path, levels_text, loudness_text, spectrum_text};
use crate::live::views::{LiveSource, mix_edit, status_line};
use acacia_audio_session_editor::live::{LiveCommandId, LiveCommandState, LiveObservation, LiveStatus};

/// Failure when parsing spectrum options or starting clip analysis.
#[derive(Debug)]
pub enum SpectrumAnalysisError {
    InvalidNumber { field: &'static str, value: String },
    InvalidWindow { value: String },
    SpawnWorker(io::Error),
}

impl From<io::Error> for SpectrumAnalysisError {
    fn from(error: io::Error) -> Self {
        Self::SpawnWorker(error)
    }
}

impl fmt::Display for SpectrumAnalysisError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidNumber { field, value } => write!(f, "{field} must be a number, not '{value}'."),
            Self::InvalidWindow { value } => write!(
                f,
                "The window is rectangular, hann, hamming or blackman, not '{value}'."
            ),
            Self::SpawnWorker(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for SpectrumAnalysisError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::SpawnWorker(error) => Some(error),
            Self::InvalidNumber { .. } | Self::InvalidWindow { .. } => None,
        }
    }
}

/// How long a reading goes without news before the view says it is held.
pub const HELD_AFTER: Duration = Duration::from_secs(1);

/// The configuration boxes, as typed. Blank means the analyzer's default.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpectrumFields {
    pub window_size: String,
    pub window: String,
    pub hop_size: String,
    pub min_hz: String,
    pub max_hz: String,
}

impl SpectrumFields {
    /// The options as the analyzer takes them. Their ranges are the analyzer's
    /// to refuse; this only reads the words.
    pub fn parse(&self) -> Result<AudioSpectrumOptions, SpectrumAnalysisError> {
        let defaults = AudioSpectrumOptions::default();
        Ok(AudioSpectrumOptions {
            window_size: number("Window size", &self.window_size)?.unwrap_or(defaults.window_size),
            window: window(&self.window)?.unwrap_or(defaults.window),
            hop_size: number("Hop", &self.hop_size)?.unwrap_or(defaults.hop_size),
            min_hz: number("Lowest frequency", &self.min_hz)?.unwrap_or(defaults.min_hz),
            max_hz: number("Highest frequency", &self.max_hz)?.or(defaults.max_hz),
        })
    }
}

fn number<T: std::str::FromStr>(field: &'static str, text: &str) -> Result<Option<T>, SpectrumAnalysisError> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    text.parse()
        .map(Some)
        .map_err(|_| SpectrumAnalysisError::InvalidNumber {
            field,
            value: text.to_owned(),
        })
}

fn window(text: &str) -> Result<Option<AudioSpectrumWindow>, SpectrumAnalysisError> {
    match text.trim().to_ascii_lowercase().as_str() {
        "" => Ok(None),
        "rectangular" => Ok(Some(AudioSpectrumWindow::Rectangular)),
        "hann" => Ok(Some(AudioSpectrumWindow::Hann)),
        "hamming" => Ok(Some(AudioSpectrumWindow::Hamming)),
        "blackman" => Ok(Some(AudioSpectrumWindow::Blackman)),
        other => Err(SpectrumAnalysisError::InvalidWindow {
            value: other.to_owned(),
        }),
    }
}

/// The newest of one analyzer's readings.
#[derive(Clone, Debug)]
pub(super) struct Held<T> {
    value: Option<T>,
    /// Nothing at or below this is news: what was held before a reset.
    floor: Option<u64>,
    sequence: Option<u64>,
    seen_at: Option<Instant>,
}

impl<T> Default for Held<T> {
    fn default() -> Self {
        Self {
            value: None,
            floor: None,
            sequence: None,
            seen_at: None,
        }
    }
}

impl<T: Clone> Held<T> {
    /// Take a reading unless it is no newer than the one held. A reading of the
    /// same sequence is the same reading; a lower one comes from before it.
    fn offer(&mut self, value: &T, sequence: u64, now: Instant) {
        let known = self.sequence.max(self.floor);
        if known.is_some_and(|known| sequence <= known) {
            return;
        }
        self.value = Some(value.clone());
        self.sequence = Some(sequence);
        self.seen_at = Some(now);
    }

    /// Nothing up to `sequence` is news.
    fn raise_floor(&mut self, sequence: u64) {
        self.floor = self.floor.max(Some(sequence));
    }

    /// A new tap counts from the start.
    fn forget(&mut self) {
        *self = Self::default();
    }

    /// The same tap measures afresh, and what comes before that is not news.
    fn restart(&mut self) {
        self.floor = self.sequence.max(self.floor);
        self.value = None;
        self.sequence = None;
        self.seen_at = None;
    }

    fn held_since(&self, now: Instant) -> Option<Duration> {
        self.seen_at
            .map(|seen| now.saturating_duration_since(seen))
            .filter(|quiet| *quiet >= HELD_AFTER)
    }
}

/// Edits whose effect a reading has to wait for.
#[derive(Clone, Debug)]
struct Gate<Id> {
    waiting: Vec<Id>,
    from_sequence: u64,
}

impl<Id> Default for Gate<Id> {
    fn default() -> Self {
        Self {
            waiting: Vec::new(),
            from_sequence: 0,
        }
    }
}

impl<Id: Copy> Gate<Id> {
    fn wait_for(&mut self, id: Id) {
        self.waiting.push(id);
    }

    /// See how the edits stand, and what the game refused.
    fn settle(&mut self, source: &impl LiveSource<CommandId = Id>) -> Option<String> {
        let mut problem = None;
        let from_sequence = &mut self.from_sequence;
        self.waiting.retain(|id| match source.command(*id) {
            Some(LiveCommandState::Pending | LiveCommandState::Accepted { .. }) => true,
            Some(LiveCommandState::Observed { sequence, .. }) => {
                *from_sequence = (*from_sequence).max(sequence);
                false
            }
            Some(LiveCommandState::Rejected { message, .. }) => {
                problem = Some(format!("The game refused: {message}"));
                false
            }
            Some(LiveCommandState::Lost { reason }) => {
                problem = Some(format!("The edit may not have reached the game: {reason}"));
                false
            }
            None => false,
        });
        problem
    }

    /// Whether an observation can show the edits.
    fn passes(&self, sequence: u64) -> bool {
        self.waiting.is_empty() && sequence >= self.from_sequence
    }
}

/// A game's bus under analysis.
#[derive(Debug)]
struct BusWatch<Id> {
    bus: BusId,
    path: String,
    options: AudioSpectrumOptions,
    spectrum: Held<SpectrumInspection>,
    loudness: Held<LoudnessInspection>,
    spectrum_gate: Gate<Id>,
    loudness_gate: Gate<Id>,
    /// Whether the game was last seen running each analyzer.
    spectrum_running: bool,
    loudness_running: bool,
    after_reset: bool,
}

#[derive(Debug)]
enum Target<Id> {
    Nothing,
    Bus(Box<BusWatch<Id>>),
    Clip {
        path: PathBuf,
        options: AudioSpectrumOptions,
        run: ClipRun,
        reading: Option<Box<ClipReading>>,
    },
}

/// What the document shows, one value per binding.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnalysisText {
    pub status: String,
    pub buses: String,
    pub levels: String,
    pub loudness: String,
    pub spectrum: String,
    pub graph: String,
}

/// The state of the analysis window.
#[derive(Debug)]
pub struct AnalysisView<Id = LiveCommandId> {
    pub bus_field: String,
    pub clip_field: String,
    pub fields: SpectrumFields,
    pub units: Units,
    target: Target<Id>,
    problem: Option<String>,
    status: Option<LiveStatus>,
    seen: Option<std::sync::Arc<LiveObservation>>,
    /// The runtime the view knows, and the last of its observations it took.
    runtime: Option<u64>,
    taken: Option<u64>,
}

impl<Id> Default for AnalysisView<Id> {
    fn default() -> Self {
        Self {
            bus_field: String::new(),
            clip_field: String::new(),
            fields: SpectrumFields::default(),
            units: Units::default(),
            target: Target::Nothing,
            problem: None,
            status: None,
            seen: None,
            runtime: None,
            taken: None,
        }
    }
}

impl<Id: Copy> AnalysisView<Id> {
    /// Read a bus of the game, the one the bus box names or Master. The tap on
    /// any bus read before stops first, so only one bus costs the game anything.
    pub fn analyze_bus(&mut self, source: &mut impl LiveSource<CommandId = Id>) {
        self.problem = self.try_analyze_bus(source).err();
    }

    fn try_analyze_bus(&mut self, source: &mut impl LiveSource<CommandId = Id>) -> Result<(), String> {
        let options = self.fields.parse().map_err(|error| error.to_string())?;
        let seen = source
            .observation()
            .ok_or_else(|| "Play the game to read its buses.".to_owned())?;
        let wanted = self.bus_field.trim();
        let info = bus_named(&seen.snapshot.buses, wanted).ok_or_else(|| {
            format!(
                "The game has no bus '{wanted}'. It has {}.",
                bus_names(&seen.snapshot.buses)
            )
        })?;
        let (bus, path) = (info.id, info.path.clone());
        self.stop(source);
        let mut watch = BusWatch {
            bus,
            path,
            options,
            spectrum: Held::default(),
            loudness: Held::default(),
            spectrum_gate: Gate::default(),
            loudness_gate: Gate::default(),
            spectrum_running: true,
            loudness_running: true,
            after_reset: false,
        };
        start_taps(&mut watch, source)?;
        self.target = Target::Bus(Box::new(watch));
        Ok(())
    }

    /// Read a clip file, a relative path being the project's.
    pub fn analyze_clip(&mut self, project: Option<&Path>) {
        self.problem = self.try_analyze_clip(project).err();
    }

    fn try_analyze_clip(&mut self, project: Option<&Path>) -> Result<(), String> {
        let options = self.fields.parse().map_err(|error| error.to_string())?;
        let typed = self.clip_field.trim();
        if typed.is_empty() {
            return Err("Name a clip file to read.".to_owned());
        }
        let path = project.map_or_else(|| PathBuf::from(typed), |root| root.join(typed));
        self.start_clip(path, options)
    }

    fn start_clip(&mut self, path: PathBuf, options: AudioSpectrumOptions) -> Result<(), String> {
        let run = ClipRun::start(path.clone(), options.clone()).map_err(|error| error.to_string())?;
        self.target = Target::Clip {
            path,
            options,
            run,
            reading: None,
        };
        Ok(())
    }

    /// Stop reading, and stop what it costs the game.
    pub fn stop(&mut self, source: &mut impl LiveSource<CommandId = Id>) {
        if let Target::Bus(watch) = &self.target {
            let stops = [
                json!({"operation": "stop_spectrum", "bus": watch.bus}),
                json!({"operation": "stop_loudness", "bus": watch.bus}),
            ];
            for stop in stops {
                // No game means no tap, and the tap's game is the only one it costs.
                let _ = mix_edit(stop).and_then(|edit| source.send(edit));
            }
        }
        self.target = Target::Nothing;
        self.problem = None;
    }

    /// Measure afresh. A clip is read again from its start.
    pub fn reset(&mut self, source: &mut impl LiveSource<CommandId = Id>) {
        self.problem = self.try_reset(source).err();
    }

    fn try_reset(&mut self, source: &mut impl LiveSource<CommandId = Id>) -> Result<(), String> {
        match &mut self.target {
            Target::Nothing => Ok(()),
            Target::Bus(watch) => {
                let edit = mix_edit(json!({"operation": "reset_loudness", "bus": watch.bus}))
                    .map_err(|error| error.to_string())?;
                let id = source.send(edit).map_err(|error| error.to_string())?;
                watch.loudness_gate.wait_for(id);
                watch.loudness.restart();
                watch.after_reset = true;
                Ok(())
            }
            Target::Clip { path, options, .. } => {
                let (path, options) = (path.clone(), options.clone());
                self.start_clip(path, options)
            }
        }
    }

    /// Take in what has happened. Costs nothing without news.
    pub fn update(&mut self, source: &mut impl LiveSource<CommandId = Id>, now: Instant) {
        self.status = source.status();
        if self.status.is_none() {
            self.forget_game();
        }
        if let Target::Clip { run, reading, .. } = &mut self.target
            && let Some(latest) = run.latest()
        {
            *reading = Some(Box::new(latest));
        }
        let Some(seen) = source.observation() else {
            return;
        };
        if self.runtime != Some(seen.runtime) {
            self.follow_runtime(seen.runtime, source);
        }
        if let Target::Bus(watch) = &mut self.target {
            for gate in [&mut watch.spectrum_gate, &mut watch.loudness_gate] {
                if let Some(problem) = gate.settle(source) {
                    self.problem = Some(problem);
                }
            }
        }
        if self.taken.is_some_and(|taken| seen.sequence <= taken) {
            return;
        }
        self.taken = Some(seen.sequence);
        self.take(&seen, now);
        self.seen = Some(seen);
    }

    /// Play stopped: what its game read is gone, and the next starts again.
    fn forget_game(&mut self) {
        if matches!(self.target, Target::Bus(_)) {
            self.target = Target::Nothing;
        }
        self.seen = None;
        self.runtime = None;
        self.taken = None;
    }

    /// The game's audio restarted, and its taps went with it.
    fn follow_runtime(&mut self, runtime: u64, source: &mut impl LiveSource<CommandId = Id>) {
        let restarted = self.runtime.is_some();
        self.runtime = Some(runtime);
        self.taken = None;
        if let (true, Target::Bus(watch)) = (restarted, &mut self.target) {
            watch.spectrum.forget();
            watch.loudness.forget();
            watch.spectrum_gate = Gate::default();
            watch.loudness_gate = Gate::default();
            watch.spectrum_running = true;
            watch.loudness_running = true;
            watch.after_reset = false;
            self.problem = start_taps(watch, source).err();
        }
    }

    fn take(&mut self, seen: &LiveObservation, now: Instant) {
        let Target::Bus(watch) = &mut self.target else {
            return;
        };
        let row: Option<&BusAnalysisInspection> = seen
            .snapshot
            .mix
            .as_ref()
            .and_then(|mix| mix.analysis.iter().find(|row| row.bus == watch.bus));
        if watch.spectrum_gate.passes(seen.sequence) {
            watch.spectrum_running = row.is_some_and(|row| row.spectrum_running);
            if !watch.spectrum_running {
                watch.spectrum.forget();
            }
            if let Some(spectrum) = row.and_then(|row| row.spectrum.as_ref()) {
                watch.spectrum.offer(spectrum, spectrum.sequence, now);
            }
        }
        if watch.loudness_gate.passes(seen.sequence) {
            watch.loudness_running = row.is_some_and(|row| row.loudness_running);
            if !watch.loudness_running {
                watch.loudness.forget();
            }
            if let Some(loudness) = row.and_then(|row| row.loudness.as_ref()) {
                // A reset applies at the next render: the first reading after
                // its edit can still be the one it was asked to forget.
                if std::mem::take(&mut watch.after_reset) {
                    watch.loudness.raise_floor(loudness.sequence);
                }
                watch.loudness.offer(loudness, loudness.sequence, now);
            }
        }
    }

    /// What to show now.
    pub fn text(&self, now: Instant) -> AnalysisText {
        let seen = self.seen.as_deref();
        let mut text = AnalysisText {
            buses: seen.map_or_else(String::new, |seen| {
                format!("Buses: {}", bus_names(&seen.snapshot.buses))
            }),
            status: status_line(self.status.as_ref(), seen.is_some()),
            ..Default::default()
        };
        let empty = SpectrumInspection::default();
        match &self.target {
            Target::Nothing => {
                text.graph = graph_path(&empty);
            }
            Target::Bus(watch) => self.bus_text(watch, seen, now, &mut text),
            Target::Clip { path, reading, .. } => clip_text(path, reading.as_deref(), self.units, &mut text),
        }
        if let Some(problem) = &self.problem {
            text.status = format!("{}\n{problem}", text.status);
        }
        text
    }

    fn bus_text(&self, watch: &BusWatch<Id>, seen: Option<&LiveObservation>, now: Instant, text: &mut AnalysisText) {
        text.status = format!("{} Reading {}.", text.status, watch.path);
        let spectrum = watch.spectrum.value.as_ref();
        let quiet = watch.spectrum.held_since(now).or(watch.loudness.held_since(now));
        if let Some(quiet) = quiet {
            text.status = format!(
                "{} No new analysis for {:.1} s, as when the game is paused.",
                text.status,
                quiet.as_secs_f32()
            );
        }
        text.levels = seen
            .and_then(|seen| seen.snapshot.buses.iter().find(|info| info.id == watch.bus))
            .map_or_else(String::new, |info| levels_text(&info.meter, self.units));
        text.loudness = watch
            .loudness
            .value
            .as_ref()
            .map_or_else(|| waiting(watch.loudness_running, "loudness"), loudness_text);
        text.spectrum = spectrum.map_or_else(
            || waiting(watch.spectrum_running, "spectrum"),
            |spectrum| spectrum_text(spectrum, self.units),
        );
        text.graph = graph_path(spectrum.unwrap_or(&SpectrumInspection::default()));
    }
}

fn clip_text(path: &Path, reading: Option<&ClipReading>, units: Units, text: &mut AnalysisText) {
    let empty = SpectrumInspection::default();
    let name = path.display();
    let Some(reading) = reading else {
        text.status = format!("Opening {name}.");
        text.graph = graph_path(&empty);
        return;
    };
    if let Some(error) = &reading.error {
        text.status = format!("{name}: {error}");
        text.graph = graph_path(&empty);
        return;
    }
    let state = if reading.finished { "Read" } else { "Reading" };
    text.status = format!(
        "{state} {name}: {:.2} s of {:.2} s.",
        reading.seconds, reading.total_seconds
    );
    text.levels = format!("Peak {}, RMS {}", units.level(reading.peak), units.level(reading.rms));
    text.loudness = reading
        .loudness
        .as_ref()
        .map_or_else(|| "Too short for a loudness reading.".to_owned(), loudness_text);
    text.spectrum = reading.spectrum.as_ref().map_or_else(
        || "Too short for a spectrum reading.".to_owned(),
        |spectrum| format!("The most each band read.\n{}", spectrum_text(spectrum, units)),
    );
    text.graph = graph_path(reading.spectrum.as_ref().unwrap_or(&empty));
}

fn start_taps<Id: Copy>(watch: &mut BusWatch<Id>, source: &mut impl LiveSource<CommandId = Id>) -> Result<(), String> {
    let spectrum = mix_edit(json!({
        "operation": "start_spectrum",
        "bus": watch.bus,
        "options": watch.options,
    }))
    .map_err(|error| error.to_string())?;
    let loudness =
        mix_edit(json!({"operation": "start_loudness", "bus": watch.bus})).map_err(|error| error.to_string())?;
    watch
        .spectrum_gate
        .wait_for(source.send(spectrum).map_err(|error| error.to_string())?);
    watch
        .loudness_gate
        .wait_for(source.send(loudness).map_err(|error| error.to_string())?);
    Ok(())
}

/// The bus a name means. Blank means Master, as the mixer calls the root.
fn bus_named<'a>(buses: &'a [AudioBusInspection], name: &str) -> Option<&'a AudioBusInspection> {
    if name.is_empty() {
        return buses.iter().find(|info| info.parent.is_none());
    }
    buses.iter().find(|info| info.path == name)
}

fn bus_names(buses: &[AudioBusInspection]) -> String {
    buses
        .iter()
        .map(|info| info.path.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

fn waiting(running: bool, what: &str) -> String {
    if running {
        format!("Waiting for a {what} reading.")
    } else {
        format!("The game is not running this {what} analysis.")
    }
}

//! A recording on disk: a game's command capture, which can replay, or the looks
//! an editor took at a game, which can only be read.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use acacia_audio::{AudioCommandCaptureLog, BusId};
use serde::{Deserialize, Serialize};

use acacia_audio_session_editor::live::LiveObservation;

/// Written to by `play.rs` as well.
const CAPTURES_DIR: &str = "audio_captures";
const CAPTURE_PREFIX: &str = "play-";
const LOOKS_PREFIX: &str = "looks-";
const EXTENSION: &str = "json";

/// Where a project's recordings are.
pub fn captures_dir(project_root: &Path) -> PathBuf {
    project_root
        .join(acacia_paths::PROJECT_MACHINE_LOCAL_DIR)
        .join(CAPTURES_DIR)
}

/// The newest capture a game of this project has written. Their names count up.
pub fn newest_capture(project_root: &Path) -> Option<PathBuf> {
    std::fs::read_dir(captures_dir(project_root))
        .ok()?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| {
            let named = path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(CAPTURE_PREFIX));
            named && path.extension().is_some_and(|extension| extension == EXTENSION)
        })
        .max()
}

/// What a profile needs of one look at a game: few enough figures to keep
/// thousands of, where the looks themselves would be megabytes each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProfileLook {
    pub seconds: f64,
    pub voices: u32,
    pub events: u32,
    pub render_avg_percent: f64,
    pub render_max_percent: f64,
    pub output_starvations: u64,
    pub stream_starvations: u64,
    pub deadline_misses: u64,
    pub voices_rejected: u64,
    pub commands_dropped: u64,
    pub resident_bytes: u64,
    pub master_peak: f32,
}

impl ProfileLook {
    pub fn of(seen: &LiveObservation, seconds: f64) -> Self {
        let snapshot = &seen.snapshot;
        let diagnostics = &snapshot.diagnostics;
        Self {
            seconds,
            voices: snapshot.voices.len() as u32,
            events: snapshot
                .events
                .as_ref()
                .map_or(0, |events| events.instances.len() as u32),
            render_avg_percent: diagnostics.render_avg_percent,
            render_max_percent: diagnostics.render_max_percent,
            output_starvations: diagnostics.output_starvations,
            stream_starvations: diagnostics.stream_starvations,
            deadline_misses: diagnostics.callback_deadline_misses,
            voices_rejected: diagnostics.voices_rejected,
            commands_dropped: diagnostics.commands_dropped,
            resident_bytes: snapshot.sample_memory.resident_bytes(),
            master_peak: snapshot
                .buses
                .iter()
                .find(|bus| bus.id == BusId(0))
                .map_or(0.0, |bus| bus.meter.peak_level()),
        }
    }
}

/// The looks an editor took at a game, from anywhere it can reach one. They say
/// what the game reported, not what it did, so nothing can replay them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LooksFile {
    pub looks: Vec<ProfileLook>,
    /// Looks the game answered with that the editor did not see.
    pub missed: u64,
    pub restarts: u32,
    /// It ended at the most it holds rather than where it was asked to.
    pub cut_short: bool,
}

#[derive(Clone, Debug)]
pub enum Recording {
    Commands(Box<AudioCommandCaptureLog>),
    Looks(LooksFile),
}

/// Failure when reading, writing, or opening an audio recording file.
#[derive(Debug)]
pub enum RecordingError {
    ReadFile { path: PathBuf, source: io::Error },
    InvalidRecording(serde_json::Error),
    WriteLooks { path: PathBuf, source: io::Error },
    SerializeLooks { path: PathBuf, source: serde_json::Error },
    SpawnWorker(io::Error),
}

impl fmt::Display for RecordingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReadFile { source, .. } => write!(f, "{source}"),
            Self::InvalidRecording(error) => write!(f, "This is not a recording: {error}"),
            Self::WriteLooks { path, source } => write!(f, "{}: {source}", path.display()),
            Self::SerializeLooks { path, source } => write!(f, "{}: {source}", path.display()),
            Self::SpawnWorker(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for RecordingError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::ReadFile { source, .. } | Self::WriteLooks { source, .. } | Self::SpawnWorker(source) => Some(source),
            Self::InvalidRecording(error) => Some(error),
            Self::SerializeLooks { source, .. } => Some(source),
        }
    }
}

/// The recording in a file. Whole files are read: this belongs on a worker.
pub fn read(path: &Path) -> Result<Recording, RecordingError> {
    let bytes = std::fs::read(path).map_err(|source| RecordingError::ReadFile {
        path: path.to_owned(),
        source,
    })?;
    if let Ok(looks) = serde_json::from_slice(&bytes) {
        return Ok(Recording::Looks(looks));
    }
    serde_json::from_slice(&bytes)
        .map(|log| Recording::Commands(Box::new(log)))
        .map_err(RecordingError::InvalidRecording)
}

/// Save looks among the project's recordings, whole or not at all.
pub fn write_looks(project_root: &Path, looks: &LooksFile) -> Result<PathBuf, RecordingError> {
    let directory = captures_dir(project_root);
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis());
    let path = directory.join(format!("{LOOKS_PREFIX}{stamp}.{EXTENSION}"));
    let draft = path.with_extension("tmp");
    let encoded = serde_json::to_vec(looks).map_err(|source| RecordingError::SerializeLooks {
        path: path.clone(),
        source,
    })?;
    std::fs::create_dir_all(&directory)
        .and_then(|()| std::fs::write(&draft, encoded))
        .and_then(|()| std::fs::rename(&draft, &path))
        .map_err(|source| RecordingError::WriteLooks {
            path: path.clone(),
            source,
        })?;
    Ok(path)
}

//! A finished take on its way into the project. A take is written outside the
//! project and comes in whole, so the importer never sees half a file. The rig
//! that wrote it cannot reach the editor, so its window brings it in.

use std::fs;
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};

use acacia_audio::{AudioCaptureFormat, AudioFileRecording};
use acacia_editor_rs::EditorContext;

use acacia_audio_session_editor::document::host;

const FOLDER: &str = "assets/audio/recordings";
const DEFAULT_NAME: &str = "take";

/// A take whose file is closed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinishedTake {
    /// Counts up from one, so a window can tell a new take from the last one.
    pub serial: u64,
    pub name: String,
    pub file: PathBuf,
    pub frames: u64,
    pub dropped_frames: u64,
}

/// A new place outside the project to write a take.
pub(in crate::media) fn scratch_file() -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let take = NEXT.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("acacia-audio-take-{}-{take}.wav", process::id()))
}

/// Remove a take's file, and the timing notes an input recording writes beside it.
pub(in crate::media) fn discard(file: &Path) {
    let _ = fs::remove_file(file);
    let _ = fs::remove_file(AudioFileRecording::timing_path(file));
}

/// The name a field holds, or the usual one for a field left empty.
pub(in crate::media) fn take_name(text: &str) -> Result<String, String> {
    let name = text.trim();
    if name.is_empty() {
        return Ok(DEFAULT_NAME.to_owned());
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ' '))
    {
        return Err(format!(
            "'{name}' is not a take name: use letters, digits, spaces, '-' and '_'."
        ));
    }
    Ok(name.to_owned())
}

pub(in crate::media) fn format_name(format: AudioCaptureFormat) -> &'static str {
    match format {
        AudioCaptureFormat::Int16 => "16-bit PCM",
        AudioCaptureFormat::Float32 => "32-bit float",
    }
}

pub(in crate::media) fn next_format(format: AudioCaptureFormat) -> AudioCaptureFormat {
    match format {
        AudioCaptureFormat::Int16 => AudioCaptureFormat::Float32,
        AudioCaptureFormat::Float32 => AudioCaptureFormat::Int16,
    }
}

/// A place for the take in the project that replaces nothing.
fn free_path(name: &str) -> Result<String, String> {
    let context = EditorContext::current().map_err(|error| error.to_string())?;
    let root = context.project_root().ok_or("No project is open")?;
    let mut path = format!("{FOLDER}/{name}.wav");
    let mut number = 1;
    while root.join(&path).exists() {
        number += 1;
        path = format!("{FOLDER}/{name}-{number}.wav");
    }
    Ok(path)
}

/// What became of the takes a window's rig has finished.
#[derive(Default)]
pub(in crate::media) struct Inbox {
    last: u64,
    pub result: String,
}

impl Inbox {
    /// Bring in the take, unless it has been here before. One the project will
    /// not take stays where it is, and the result says where.
    pub(in crate::media) fn receive(&mut self, take: Option<&FinishedTake>) {
        let Some(take) = take.filter(|take| take.serial != self.last) else {
            return;
        };
        self.last = take.serial;
        let imported = free_path(&take.name).and_then(|path| {
            let bytes = fs::read(&take.file).map_err(|error| error.to_string())?;
            host::write_bytes(&path, &bytes, "Record Audio").map_err(|error| error.to_string())?;
            Ok(path)
        });
        self.result = match imported {
            Ok(path) => {
                discard(&take.file);
                let dropped = match take.dropped_frames {
                    0 => String::new(),
                    frames => format!(" {frames} frames were dropped."),
                };
                format!("{path}: {} frames, imported.{dropped}", take.frames)
            }
            Err(error) => format!(
                "The take could not be imported: {error}. It is kept at {}",
                take.file.display()
            ),
        };
    }
}

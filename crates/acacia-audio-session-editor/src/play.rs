//! The audio package in a Play session: the game's audio output and command
//! capture host.

use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use acacia_app::App;
use acacia_audio::engine::AudioState;
use acacia_audio::{
    AudioCommandCapture, AudioCommandCaptureLog, AudioCommandCaptureOptions, AudioError, AudioLiveCaptureHost,
    AudioLiveCaptureResource,
};
use acacia_editor_runtime::PlayStart;

/// Read by `live/views/recording/file.rs`.
const CAPTURES_DIR: &str = "audio_captures";
/// How long a closing capture waits for the render to answer what it was sent.
/// A log closed sooner says what never answered, and reads as incomplete.
const CAPTURE_SETTLE: Duration = Duration::from_secs(1);
const CAPTURE_SETTLE_POLL: Duration = Duration::from_millis(10);

/// The command captures of one Play session. Each log gets a file of its own
/// when its capture closes, written off the game's frame.
struct PlayCaptures {
    directory: PathBuf,
    running: Option<AudioCommandCapture>,
    last_stamp: u128,
    writers: Vec<JoinHandle<()>>,
}

impl PlayCaptures {
    fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            running: None,
            last_stamp: 0,
            writers: Vec::new(),
        }
    }

    /// A name later than every earlier one, so the newest log is the greatest.
    fn next_path(&mut self) -> PathBuf {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_millis());
        self.last_stamp = now.max(self.last_stamp + 1);
        self.directory.join(format!("play-{}.json", self.last_stamp))
    }
}

impl AudioLiveCaptureHost for PlayCaptures {
    fn start(&mut self, audio: &AudioState) -> Result<(), AudioError> {
        if self.running.is_some() {
            return Err(AudioError::InvalidParameter {
                name: "live update",
                reason: "a capture is already running",
            });
        }
        self.writers.retain(|writer| !writer.is_finished());
        self.running = Some(audio.capture_commands(AudioCommandCaptureOptions::default())?);
        Ok(())
    }

    fn stop(&mut self) -> Result<(), AudioError> {
        let capture = self.running.take().ok_or(AudioError::InvalidParameter {
            name: "live update",
            reason: "no capture is running",
        })?;
        capture.stop();
        let path = self.next_path();
        self.writers.push(std::thread::spawn(move || {
            let log = settled_log(&capture);
            if let Err(error) = write_log(&path, &log) {
                tracing::warn!("Could not keep the capture at {}: {error}", path.display());
            }
        }));
        Ok(())
    }
}

/// Stop closes the capture a session left running.
impl Drop for PlayCaptures {
    fn drop(&mut self) {
        let _ = self.stop();
        for writer in self.writers.drain(..) {
            let _ = writer.join();
        }
    }
}

/// What a closed capture holds once the render has answered it, or when it has
/// waited long enough for that.
fn settled_log(capture: &AudioCommandCapture) -> AudioCommandCaptureLog {
    let deadline = Instant::now() + CAPTURE_SETTLE;
    loop {
        let log = capture.snapshot();
        let status = &log.status;
        let settled = status.queued == 0 && status.pending_render_blocks == 0 && !status.pending_input_observations;
        if settled || Instant::now() >= deadline {
            return log;
        }
        std::thread::sleep(CAPTURE_SETTLE_POLL);
    }
}

/// Replace the file whole, so that no reader sees half of it.
fn write_log(path: &Path, log: &AudioCommandCaptureLog) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let draft = path.with_extension("json.tmp");
    std::fs::write(&draft, serde_json::to_vec(log)?)?;
    std::fs::rename(&draft, path)
}

const AUDIO: PlayStart = PlayStart {
    package: "acacia-audio",
    start,
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(AUDIO);
}

/// Open the project's audio output the way the player's `boot_project` does,
/// after the authored settings load, and attach the command capture host.
fn start(app: &mut App, project_root: &Path) {
    app.add_plugin(acacia_audio::AudioPlugin);
    install(app, project_root);
}

/// Attach command capture hosting for `"acacia.audio"` inspection commands.
fn install(app: &mut App, project_root: &Path) {
    let captures_dir = project_root
        .join(acacia_paths::PROJECT_MACHINE_LOCAL_DIR)
        .join(CAPTURES_DIR);
    app.add_resource(AudioLiveCaptureResource::new(PlayCaptures::new(captures_dir)));
    app.add_shutdown_hook("audio live capture", |world| {
        world.remove_resource::<AudioLiveCaptureResource>();
        Ok(())
    });
}

#[cfg(test)]
#[path = "tests/play.rs"]
mod tests;

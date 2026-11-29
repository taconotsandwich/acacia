//! The audio package in a Play session: the game's audio output and its
//! live-update service.
//!
//! The editor may run Play in another process, so it learns where the service
//! is from a file under the project's machine-local directory, which holds the
//! token and is removed on Stop. Its format has one reader, `live/endpoint.rs`.
//! A session that crashes leaves the file behind; its port refuses, or whoever
//! has it now refuses the token, and the next Play writes over it.

use std::io::Write;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use acacia_app::App;
use acacia_audio::{
    AudioCommandCapture, AudioCommandCaptureLog, AudioCommandCaptureOptions, AudioError,
    AudioEvents, AudioInput, AudioLiveCaptureHost, AudioLiveContext, AudioLiveUpdate,
    AudioLiveUpdateOptions, AudioMixer, AudioState, BeatClock,
};
use acacia_audio_device::processor::AudioProcessors;
use acacia_ecs::{Phase, Res, ResMut, Resource};
use acacia_editor_runtime::PlayStart;
use serde::Serialize;

const ENDPOINT_FILE: &str = "audio_live.json";
/// Read by `live/views/recording/file.rs`.
const CAPTURES_DIR: &str = "audio_captures";
/// How long a closing capture waits for the render to answer what it was sent.
/// A log closed sooner says what never answered, and reads as incomplete.
const CAPTURE_SETTLE: Duration = Duration::from_secs(1);
const CAPTURE_SETTLE_POLL: Duration = Duration::from_millis(10);

#[derive(Serialize)]
struct Endpoint<'a> {
    address: SocketAddr,
    token: &'a str,
}

struct AudioLiveService {
    update: AudioLiveUpdate,
    endpoint: PathBuf,
    /// The last failure, reported once rather than every frame.
    failure: Option<String>,
    captures: PlayCaptures,
}

impl Resource for AudioLiveService {}

impl AudioLiveService {
    fn start(project_root: &Path) -> Result<Self, String> {
        let options = AudioLiveUpdateOptions::default();
        let token = options.token.clone();
        let update = AudioLiveUpdate::bind(options).map_err(|error| error.to_string())?;
        let machine_local = project_root.join(acacia_paths::PROJECT_MACHINE_LOCAL_DIR);
        let endpoint = machine_local.join(ENDPOINT_FILE);
        publish(
            &endpoint,
            &Endpoint {
                address: update.status().address,
                token: &token,
            },
        )
        .map_err(|error| format!("{}: {error}", endpoint.display()))?;
        Ok(Self {
            update,
            endpoint,
            failure: None,
            captures: PlayCaptures::new(machine_local.join(CAPTURES_DIR)),
        })
    }
}

impl Drop for AudioLiveService {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.endpoint);
    }
}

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
        self.directory
            .join(format!("play-{}.json", self.last_stamp))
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
        let settled = status.queued == 0
            && status.pending_render_blocks == 0
            && !status.pending_input_observations;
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

/// Replace the file whole, readable by this user alone, so that no reader sees
/// half of it and no other user sees the token. The draft is closed before the
/// rename, which Windows refuses while it is open.
fn publish(path: &Path, endpoint: &Endpoint<'_>) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let draft = path.with_extension(format!("{}.tmp", std::process::id()));
    let _ = std::fs::remove_file(&draft);
    let written = acacia_paths::create_private_file(&draft)
        .and_then(|mut file| file.write_all(&serde_json::to_vec(endpoint)?))
        .and_then(|()| std::fs::rename(&draft, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&draft);
    }
    written
}

const AUDIO: PlayStart = PlayStart {
    package: "acacia-audio",
    start,
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(AUDIO);
}

/// Open the project's audio output the way the player's `boot_project` does,
/// after the authored settings load, and the live-update service on it. A
/// host without an output device still enters Play: the audio runtime reports
/// the device it could not open and carries on with a clock that does not
/// advance, exactly as the player does.
fn start(app: &mut App, project_root: &Path) {
    app.add_plugin(acacia_audio::AudioPlugin);
    install(app, project_root);
}

/// Open the service on an app whose audio is installed. The game plays on
/// without it if it cannot open.
fn install(app: &mut App, project_root: &Path) {
    match AudioLiveService::start(project_root) {
        Ok(service) => {
            app.add_resource(service);
            app.add_system(Phase::LateUpdate, poll_audio_live);
            app.add_shutdown_hook("audio live update", |world| {
                world.remove_resource::<AudioLiveService>();
                Ok(())
            });
        }
        Err(error) => {
            tracing::warn!("Audio live update is not available in this Play session: {error}");
        }
    }
}

/// One bounded turn of socket work and edits, on the game's own frame.
#[allow(clippy::too_many_arguments)] // ECS parameters declare each resource access.
fn poll_audio_live(
    mut service: ResMut<'_, AudioLiveService>,
    mut audio: ResMut<'_, AudioState>,
    mut mixer: ResMut<'_, AudioMixer>,
    mut events: Option<ResMut<'_, AudioEvents>>,
    mut beat: Option<ResMut<'_, BeatClock>>,
    input: Option<Res<'_, AudioInput>>,
    processors: Option<Res<'_, AudioProcessors>>,
) {
    let service = &mut *service;
    let mut context = AudioLiveContext {
        audio: &mut audio,
        mixer: &mut mixer,
        events: events.as_deref_mut(),
        beat: beat.as_deref_mut(),
        input: input.as_deref(),
        processors: processors.as_deref(),
        capture: Some(&mut service.captures),
    };
    let failure = service
        .update
        .poll(&mut context)
        .err()
        .map(|error| error.to_string());
    if failure != service.failure {
        if let Some(failure) = &failure {
            tracing::warn!("Audio live update failed: {failure}");
        }
        service.failure = failure;
    }
}

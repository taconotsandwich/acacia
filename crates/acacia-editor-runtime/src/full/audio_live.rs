//! The game's audio live-update service, open for one Play session.
//!
//! The editor may run Play in another process, so it learns where the service
//! is from a file under the project's machine-local directory, which holds the
//! token and is removed on Stop. Its format has one reader,
//! `crates/acacia-audio-editor/src/live/endpoint.rs`. A session that crashes
//! leaves the file behind; its port refuses, or whoever has it now refuses the
//! token, and the next Play writes over it.

use std::io::Write;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use acacia_app::App;
use acacia_audio::processor::AudioProcessors;
use acacia_audio::{
    AudioEvents, AudioInput, AudioLiveContext, AudioLiveUpdate, AudioLiveUpdateOptions, AudioMixer,
    AudioState, BeatClock,
};
use acacia_ecs::{Phase, Res, ResMut, Resource};
use serde::Serialize;

const ENDPOINT_FILE: &str = "audio_live.json";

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
}

impl Resource for AudioLiveService {}

impl AudioLiveService {
    fn start(project_root: &Path) -> Result<Self, String> {
        let options = AudioLiveUpdateOptions::default();
        let token = options.token.clone();
        let update = AudioLiveUpdate::bind(options).map_err(|error| error.to_string())?;
        let endpoint = project_root
            .join(acacia_paths::PROJECT_MACHINE_LOCAL_DIR)
            .join(ENDPOINT_FILE);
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
        })
    }
}

impl Drop for AudioLiveService {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.endpoint);
    }
}

/// Replace the file whole, readable by this user alone where the platform can
/// say so, so that no reader sees half of it and no other user sees the token.
fn publish(path: &Path, endpoint: &Endpoint<'_>) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let draft = path.with_extension(format!("{}.tmp", std::process::id()));
    let _ = std::fs::remove_file(&draft);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let written = options.open(&draft).and_then(|mut file| {
        file.write_all(&serde_json::to_vec(endpoint)?)?;
        std::fs::rename(&draft, path)
    });
    if written.is_err() {
        let _ = std::fs::remove_file(&draft);
    }
    written
}

/// Open the service on an app whose audio is installed. The game plays on
/// without it if it cannot open.
pub(super) fn install(app: &mut App, project_root: &Path) {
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
    let mut context = AudioLiveContext {
        audio: &mut audio,
        mixer: &mut mixer,
        events: events.as_deref_mut(),
        beat: beat.as_deref_mut(),
        input: input.as_deref(),
        processors: processors.as_deref(),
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

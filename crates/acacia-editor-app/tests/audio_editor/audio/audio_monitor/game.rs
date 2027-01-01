//! The running window's hands, and a game for it to read: real audio and a real
//! remote inspection server, polled deterministically as its frames would.

use acacia_audio::engine::AudioClipInternal;
use std::cell::RefCell;
use std::f32::consts::PI;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use acacia_audio::{
    Audio, AudioBusId, AudioClip, AudioCommandCapture, AudioCommandCaptureOptions, AudioError, AudioFade,
    AudioHdrConfig, AudioLiveCaptureHost, AudioLiveCaptureResource, AudioMixerSettings, AudioPlayOptions, AudioPlugin,
    AudioVoiceId, engine::AudioState,
};
use acacia_inspection::{InspectToken, PlaySessionId, RemoteInspectConfig, RemoteInspectionServer};

use crate::audio_documents::Documents;
use crate::transport::inspect_backend;
use crate::*;

pub(in crate::audio_authoring) const RATE: usize = 48_000;
const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn shown_canvas(editor: &mut Documents, id: &str) -> acacia_core::Entity {
    editor.settle(&format!("{id} is shown"), |editor| editor.canvas(id).is_some());
    editor.canvas(id).unwrap()
}

/// The size an element was laid out at.
pub(super) fn laid_out_size(editor: &mut Documents, id: &str) -> [f32; 2] {
    let canvas = shown_canvas(editor, id);
    let store = editor.app.world.resource::<UIDocumentStore>();
    let document = store.get(canvas).unwrap();
    let element = document.element_handle(&editor.app.world, id).unwrap();
    let rect = acacia_ui_mount::presentation_element_rect(&editor.app.world, document, element).unwrap();
    [rect.width.get(), rect.height.get()]
}

/// What a binding holds, in the document of the element `id`.
pub(super) fn bound_text(editor: &mut Documents, id: &str, binding: &str) -> String {
    let canvas = shown_canvas(editor, id);
    let store = editor.app.world.resource::<UIDocumentStore>();
    let document = store.get(canvas).unwrap();
    match acacia_ui_mount::presentation_binding(document, acacia_ui_api::UIBindingId::from_name(binding)) {
        Ok(Some(value)) => value.as_text().unwrap_or_default().to_owned(),
        _ => String::new(),
    }
}

/// A window on an empty world Play can start from.
pub(in crate::audio_authoring) fn editor(window: &'static str) -> Documents {
    let editor = Documents::package_window(window, |_| {});
    // After the services start, which install the default backend of their own.
    editor
        .thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            session
                .install_play_backend(inspect_backend::InspectingBackend::new(
                    crate::transport::Backend::default(),
                ))
                .unwrap();
        })
        .unwrap();
    editor
}

struct CoreWorld {
    app: App,
    frame_count: u64,
}

pub(in crate::audio_authoring) struct Game {
    core: Arc<Mutex<CoreWorld>>,
    server: RemoteInspectionServer,
    project: PathBuf,
}

/// Keeps captures as Play does, on the frame.
struct Captures {
    directory: PathBuf,
    running: Option<AudioCommandCapture>,
    written: u32,
}

impl AudioLiveCaptureHost for Captures {
    fn start(&mut self, audio: &AudioState) -> Result<(), AudioError> {
        self.running = Some(audio.capture_commands(AudioCommandCaptureOptions::default())?);
        Ok(())
    }

    fn stop(&mut self) -> Result<(), AudioError> {
        let capture = self.running.take().ok_or(AudioError::InvalidParameter {
            name: "live update",
            reason: "no capture is running",
        })?;
        capture.stop();
        std::fs::create_dir_all(&self.directory).unwrap();
        self.written += 1;
        std::fs::write(
            self.directory.join(format!("play-{:04}.json", self.written)),
            serde_json::to_vec(&capture.snapshot()).unwrap(),
        )
        .unwrap();
        Ok(())
    }
}

impl Game {
    /// A game of the project, its inspection endpoint registered for the test backend.
    pub(in crate::audio_authoring) fn start(project: &Path) -> RefCell<Self> {
        Self::start_on(project, AudioMixerSettings::default())
    }

    /// The game of [`Self::start`], on the mix of `config`.
    pub(in crate::audio_authoring) fn start_on(project: &Path, config: AudioMixerSettings) -> RefCell<Self> {
        let mut app = App::new();
        app.add_plugin(acacia_loader::AssetLoaderPlugin);
        app.add_resource(AudioMixerSettings {
            sample_rate: RATE as u32,
            ..config
        });
        app.add_plugin(AudioPlugin::without_output());
        let token = InspectToken::from_hex(TOKEN).unwrap();
        let server = RemoteInspectionServer::bind_from_world(
            RemoteInspectConfig::new("127.0.0.1:0".parse().unwrap(), token.clone()),
            PlaySessionId::fresh(),
            &app.world,
        )
        .unwrap();
        inspect_backend::register_inspect_target(project, server.endpoint(), token, std::time::Duration::from_secs(1));
        let core = Arc::new(Mutex::new(CoreWorld { app, frame_count: 0 }));
        let wake_core = Arc::clone(&core);
        let wake_server = server.clone();
        let draining = Arc::new(AtomicBool::new(false));
        let wake_draining = Arc::clone(&draining);
        server.set_waker(move || {
            if wake_draining.swap(true, Ordering::AcqRel) {
                return;
            }
            let wake_core = Arc::clone(&wake_core);
            let wake_server = wake_server.clone();
            let wake_draining = Arc::clone(&wake_draining);
            std::thread::spawn(move || {
                while wake_draining.load(Ordering::Acquire) {
                    wake_draining.store(false, Ordering::Release);
                    if let Ok(mut guard) = wake_core.lock() {
                        let frame = guard.frame_count;
                        wake_server.drain(&mut guard.app.world, frame);
                    }
                }
            });
        });
        RefCell::new(Self {
            core,
            server,
            project: project.to_path_buf(),
        })
    }

    /// Run `f` against the live game world behind its lock.
    pub(in crate::audio_authoring) fn with_world<R>(&self, f: impl FnOnce(&mut acacia_ecs::World) -> R) -> R {
        let mut core = self.core.lock().unwrap();
        f(&mut core.app.world)
    }

    /// Answer capture edits, keeping the logs where the project's are read from.
    pub(in crate::audio_authoring) fn keep_captures(&mut self, project: &Path) {
        self.with_world(|world| {
            world.insert_resource(AudioLiveCaptureResource::new(Captures {
                directory: project.join("caches").join("audio_captures"),
                running: None,
                written: 0,
            }));
        });
    }

    pub(in crate::audio_authoring) fn set_bus_hdr(&mut self, bus: AudioBusId, config: Option<AudioHdrConfig>) {
        self.with_world(|world| {
            AudioState::of_mut(&mut world.resource_mut::<Audio>())
                .set_bus_hdr(bus, config)
                .unwrap();
        });
    }

    /// A centered, looping sine whose loop lands on a whole cycle.
    pub(in crate::audio_authoring) fn tone(&mut self, hz: f32, level: f32) -> AudioVoiceId {
        self.play_looping(sine(hz, level, RATE / 5).into())
    }

    /// A centered, looping constant, whose readings are the level itself.
    pub(super) fn hold(&mut self, level: f32) -> AudioVoiceId {
        self.play_looping(vec![level; RATE / 5].into())
    }

    fn play_looping(&mut self, samples: Arc<[f32]>) -> AudioVoiceId {
        let frames = samples.len();
        let clip = AudioClip::buffered(samples, RATE as u32, 1, frames as u64, frames as f64 / RATE as f64);
        let options = AudioPlayOptions {
            looping: true,
            ..Default::default()
        };
        self.with_world(|world| {
            AudioState::of_mut(&mut world.resource_mut::<Audio>())
                .play(&clip, &options)
                .unwrap()
        })
    }

    pub(in crate::audio_authoring) fn silence(&mut self, voice: AudioVoiceId) {
        self.with_world(|world| {
            AudioState::of_mut(&mut world.resource_mut::<Audio>())
                .stop_at(voice, 0.into(), AudioFade::IMMEDIATE)
                .unwrap()
        });
    }

    /// A tenth of a second of the game: its sound, then its inspection server.
    pub(in crate::audio_authoring) fn frame(&mut self) {
        let mut core = self.core.lock().unwrap();
        {
            let mut audio = core.app.world.resource_mut::<Audio>();
            let state = AudioState::of_mut(&mut audio);
            state.render(RATE / 10).unwrap();
            state.reconcile_voices();
        }
        core.frame_count += 1;
        let frame = core.frame_count;
        self.server.drain(&mut core.app.world, frame);
    }
}

impl Drop for Game {
    fn drop(&mut self) {
        inspect_backend::clear_inspect_target(&self.project);
    }
}

pub(super) fn sine(hz: f32, level: f32, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|frame| level * (2.0 * PI * hz * frame as f32 / RATE as f32).sin())
        .collect()
}

/// A mono, 16 bit WAV file of the samples.
pub(super) fn wav_of(samples: &[f32]) -> Vec<u8> {
    let mut bytes = crate::audio_documents::wav_of(samples.len() as u32);
    let data = bytes.len() - samples.len() * 2;
    for (slot, sample) in bytes[data..].as_chunks_mut::<2>().0.iter_mut().zip(samples) {
        slot.copy_from_slice(&((sample * 32_767.0) as i16).to_le_bytes());
    }
    bytes
}

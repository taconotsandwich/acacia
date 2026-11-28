//! The running window's hands, and a game for it to read: real audio and a real
//! service, polled from this thread as its frames would.

use std::cell::RefCell;
use std::f32::consts::PI;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use acacia_audio::{
    AudioClip, AudioCommandCapture, AudioCommandCaptureOptions, AudioConfig, AudioError,
    AudioLiveCaptureHost, AudioLiveContext, AudioLiveUpdate, AudioLiveUpdateOptions, AudioMixer,
    AudioPlugin, AudioState, Fade, PlayOptions, VoiceId,
};
use acacia_audio_session_editor::live::endpoint_path;

use crate::audio_documents::Documents;
use crate::*;

pub(in crate::audio_authoring) const RATE: usize = 48_000;
const TOKEN: &str = "12345678901234567890123456789012";

fn shown_canvas(editor: &mut Documents, id: &str) -> acacia_core::Entity {
    editor.settle(&format!("{id} is shown"), |editor| {
        editor.canvas(id).is_some()
    });
    editor.canvas(id).unwrap()
}

/// The size an element was laid out at.
pub(super) fn laid_out_size(editor: &mut Documents, id: &str) -> [f32; 2] {
    let canvas = shown_canvas(editor, id);
    let store = editor.app.world.resource::<UiDocumentStore>();
    let document = store.get(canvas).unwrap();
    let element = document.element_handle(id).unwrap();
    let rect =
        acacia_ui_mount::presentation_element_rect(&editor.app.world, document, element).unwrap();
    [rect.width.get(), rect.height.get()]
}

/// What a binding holds, in the document of the element `id`.
pub(super) fn bound_text(editor: &mut Documents, id: &str, binding: &str) -> String {
    let canvas = shown_canvas(editor, id);
    let store = editor.app.world.resource::<UiDocumentStore>();
    let document = store.get(canvas).unwrap();
    match acacia_ui_mount::presentation_binding(
        document,
        acacia_ui_api::UiBindingId::from_name(binding),
    ) {
        Ok(Some(acacia_ui_mount::UiBindingValue::Text(text))) => text.to_string(),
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
                .install_play_backend(crate::transport::Backend::default())
                .unwrap();
        })
        .unwrap();
    editor
}

pub(in crate::audio_authoring) struct Game {
    _app: App,
    pub(in crate::audio_authoring) state: AudioState,
    pub(in crate::audio_authoring) mixer: AudioMixer,
    service: AudioLiveUpdate,
    captures: Option<Captures>,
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
            self.directory
                .join(format!("play-{:04}.json", self.written)),
            serde_json::to_vec(&capture.snapshot()).unwrap(),
        )
        .unwrap();
        Ok(())
    }
}

impl Game {
    /// A game of the project, its service published for the editor to find.
    pub(in crate::audio_authoring) fn start(project: &Path) -> RefCell<Self> {
        Self::start_on(project, AudioConfig::default())
    }

    /// The game of [`Self::start`], on the mix of `config`.
    pub(in crate::audio_authoring) fn start_on(
        project: &Path,
        config: AudioConfig,
    ) -> RefCell<Self> {
        let mut app = App::new();
        app.add_plugin(acacia_loader::AssetLoaderPlugin);
        app.add_resource(AudioConfig {
            sample_rate: RATE as u32,
            ..config
        });
        app.add_plugin(AudioPlugin::without_output());
        let state = app.world.remove_resource::<AudioState>().unwrap();
        let mixer = app.world.remove_resource::<AudioMixer>().unwrap();
        let service = AudioLiveUpdate::bind(AudioLiveUpdateOptions {
            token: TOKEN.to_owned(),
            ..AudioLiveUpdateOptions::default()
        })
        .unwrap();
        let path = endpoint_path(project);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let address = service.status().address;
        std::fs::write(
            path,
            format!(r#"{{"address":"{address}","token":"{TOKEN}"}}"#),
        )
        .unwrap();
        RefCell::new(Self {
            _app: app,
            state,
            mixer,
            service,
            captures: None,
        })
    }

    /// Answer capture edits, keeping the logs where the project's are read from.
    pub(in crate::audio_authoring) fn keep_captures(&mut self, project: &Path) {
        self.captures = Some(Captures {
            directory: project.join("caches").join("audio_captures"),
            running: None,
            written: 0,
        });
    }

    /// A centered, looping sine whose loop lands on a whole cycle.
    pub(in crate::audio_authoring) fn tone(&mut self, hz: f32, level: f32) -> VoiceId {
        self.play_looping(sine(hz, level, RATE / 5).into())
    }

    /// A centered, looping constant, whose readings are the level itself.
    pub(super) fn hold(&mut self, level: f32) -> VoiceId {
        self.play_looping(vec![level; RATE / 5].into())
    }

    fn play_looping(&mut self, samples: Arc<[f32]>) -> VoiceId {
        let frames = samples.len();
        let clip = AudioClip::buffered(
            samples,
            RATE as u32,
            1,
            frames as u64,
            frames as f64 / RATE as f64,
        );
        let options = PlayOptions {
            looping: true,
            ..Default::default()
        };
        self.state.play(&clip, &options).unwrap()
    }

    pub(in crate::audio_authoring) fn silence(&mut self, voice: VoiceId) {
        self.state.stop(voice, Fade::NONE).unwrap();
    }

    /// A tenth of a second of the game: its sound, then its service.
    pub(in crate::audio_authoring) fn frame(&mut self) {
        self.state.render(RATE / 10).unwrap();
        self.state.reconcile_voices();
        let mut context = AudioLiveContext {
            audio: &mut self.state,
            mixer: &mut self.mixer,
            events: None,
            beat: None,
            input: None,
            processors: None,
            capture: self
                .captures
                .as_mut()
                .map(|host| host as &mut dyn AudioLiveCaptureHost),
        };
        self.service.poll(&mut context).unwrap();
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

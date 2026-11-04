//! The running window's hands, and a game for it to read: real audio and a real
//! service, polled from this thread as its frames would.

use std::cell::RefCell;
use std::f32::consts::PI;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use acacia_audio_editor::audio::{
    AudioClip, AudioCommandCapture, AudioCommandCaptureOptions, AudioError, AudioLiveCaptureHost,
    AudioLiveContext, AudioLiveUpdate, AudioLiveUpdateOptions, AudioMixer, AudioPlugin, AudioState,
    Fade, PlayOptions, VoiceId,
};
use acacia_audio_editor::live::endpoint_path;

use crate::audio_documents::Documents;
use crate::*;

pub(super) const RATE: usize = 48_000;
const TOKEN: &str = "12345678901234567890123456789012";

fn canvas_of(editor: &Documents, id: &str) -> Option<acacia_core::Entity> {
    editor
        .app
        .world
        .resource::<UiDocumentStore>()
        .iter()
        .find(|(_, document)| document.element_handle(id).is_some())
        .map(|(canvas, _)| *canvas)
}

fn shown_canvas(editor: &mut Documents, id: &str) -> acacia_core::Entity {
    editor.settle(&format!("{id} is shown"), |editor| {
        canvas_of(editor, id).is_some()
    });
    canvas_of(editor, id).unwrap()
}

pub(super) fn type_into(editor: &mut Documents, id: &str, value: &str) {
    let canvas = shown_canvas(editor, id);
    let source = {
        let store = editor.app.world.resource::<UiDocumentStore>();
        let document = store.get(canvas).unwrap();
        let element = document.element_handle(id).unwrap();
        acacia_ui::UiActionSource::new(document, document.resolve(element).unwrap())
    };
    type_field(&mut editor.app, canvas, &source, value);
}

pub(super) fn click(editor: &mut Documents, id: &str) {
    let canvas = shown_canvas(editor, id);
    let center = {
        let store = editor.app.world.resource::<UiDocumentStore>();
        let document = store.get(canvas).unwrap();
        let element = document.element_handle(id).unwrap();
        let rect =
            acacia_ui::presentation_element_rect(&editor.app.world, document, element).unwrap();
        assert!(
            rect.width.get() > 0.0 && rect.height.get() > 0.0,
            "{id} has no size to click"
        );
        [
            rect.x + rect.width.get() / 2.0,
            rect.y + rect.height.get() / 2.0,
        ]
    };
    pointer_frame(&mut editor.app, center, true);
    pointer_frame(&mut editor.app, center, false);
    run_until_idle(&mut editor.app);
}

/// The size an element was laid out at.
pub(super) fn laid_out_size(editor: &mut Documents, id: &str) -> [f32; 2] {
    let canvas = shown_canvas(editor, id);
    let store = editor.app.world.resource::<UiDocumentStore>();
    let document = store.get(canvas).unwrap();
    let element = document.element_handle(id).unwrap();
    let rect = acacia_ui::presentation_element_rect(&editor.app.world, document, element).unwrap();
    [rect.width.get(), rect.height.get()]
}

/// What a binding holds, in the document of the element `id`.
pub(super) fn bound_text(editor: &mut Documents, id: &str, binding: &str) -> String {
    let canvas = shown_canvas(editor, id);
    let store = editor.app.world.resource::<UiDocumentStore>();
    let document = store.get(canvas).unwrap();
    match acacia_ui::presentation_binding(document, acacia_ui_api::UiBindingId::from_name(binding))
    {
        Ok(Some(acacia_ui::UiBindingValue::Text(text))) => text.to_string(),
        _ => String::new(),
    }
}

/// A window on an empty world Play can start from.
pub(super) fn editor(window: &'static str) -> Documents {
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

pub(super) fn enter_play(editor: &mut Documents) {
    editor
        .thread
        .handle()
        .with_session(|session| {
            assert!(session.enter_play_mode().unwrap().is_success());
        })
        .unwrap();
    run_until_idle(&mut editor.app);
}

pub(super) fn exit_play(editor: &mut Documents) {
    editor
        .thread
        .handle()
        .with_session(|session| {
            assert!(session.exit_play_mode().unwrap().is_success());
        })
        .unwrap();
    run_until_idle(&mut editor.app);
}

pub(super) struct Game {
    _app: App,
    pub(super) state: AudioState,
    pub(super) mixer: AudioMixer,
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
    pub(super) fn start(project: &Path) -> RefCell<Self> {
        let mut app = App::new();
        app.add_plugin(acacia_loader::AssetLoaderPlugin);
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
    pub(super) fn keep_captures(&mut self, project: &Path) {
        self.captures = Some(Captures {
            directory: project.join("caches").join("audio_captures"),
            running: None,
            written: 0,
        });
    }

    /// A centered, looping sine whose loop lands on a whole cycle.
    pub(super) fn tone(&mut self, hz: f32, level: f32) -> VoiceId {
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

    pub(super) fn silence(&mut self, voice: VoiceId) {
        self.state.stop(voice, Fade::NONE).unwrap();
    }

    /// A tenth of a second of the game: its sound, then its service.
    pub(super) fn frame(&mut self) {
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

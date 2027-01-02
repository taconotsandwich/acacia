//! Instrument authoring without a window: each edit runs through the merge a
//! document stage makes, and the runtime plays what comes out.

#[path = "event/blend.rs"]
mod blend;
#[path = "event/instrument.rs"]
mod instrument;
#[path = "event/sequence.rs"]
mod sequence;
#[path = "event/switch.rs"]
mod switch;
#[path = "event/variants.rs"]
mod variants;
#[path = "event/virtualization.rs"]
mod virtualization;

use acacia_audio::engine::AudioClipInternal;
use acacia_audio::engine::RawId as _;
use acacia_audio::engine::{AudioBanksInternal as _, AudioMixerInternal as _};
use std::collections::HashMap;
use std::sync::Arc;

use acacia_app::App;
use acacia_audio::{
    Audio, AudioBank, AudioBankLoadOptions, AudioClip, AudioClipLoadType, AudioCodec, AudioCommand, AudioError,
    AudioEvent, AudioEventDefinition, AudioEventId, AudioEvents, AudioInspection, AudioMixer, AudioMixerSettings,
    AudioPlugin, AudioSnapshot, BeatClock, Quantization, engine::AudioState,
};
use acacia_audio_codec::stream::source::StreamSource;
use acacia_loader::{AssetLoaderPlugin, Handle};
use acacia_script_host::editor::AssetId;

use acacia_audio_session_editor::document::{document_table, merge_document};

/// The seed the audio plugin gives a game.
pub(super) const SEED: u64 = 0x6163_6163_6961;

pub(super) const EVENT: &str = "# Authored by hand.\ntype = \"acacia.audio.audioevent\"\nname = \"step\"\nbus = \"Master\"\npriority = 128\nmax_instances = 32\nstealing = \"oldest\"\n\n[instrument]\ntype = \"single\"\nclip = \"one\"\n";

pub(super) fn parse(text: &str) -> AudioEventDefinition {
    toml::from_str(text).unwrap()
}

/// `text` after `edit`, by the same merge a document stage makes.
pub(super) fn authored(text: &str, edit: impl FnOnce(&mut AudioEventDefinition)) -> String {
    let before = parse(text);
    let mut after = before.clone();
    edit(&mut after);
    merge_document(
        text,
        &document_table(&before).unwrap(),
        &document_table(&after).unwrap(),
    )
    .unwrap()
}

type Clips = HashMap<String, Handle<AudioClip>>;

/// The runtime on a seed the test picks, with what it would send the mixer in
/// hand. Nothing renders here, so voices never end by themselves.
pub(super) struct Runtime {
    pub(super) events: AudioEvents,
    pub(super) audio: AudioState,
    pub(super) mixer: AudioMixer,
    beat: BeatClock,
    commands: crossbeam_channel::Receiver<AudioCommand>,
    clips: Clips,
    definitions: HashMap<String, Handle<AudioEvent>>,
}

impl Runtime {
    pub(super) fn new(seed: u64) -> Self {
        let config = AudioMixerSettings::default();
        let (sender, commands) = crossbeam_channel::bounded(1024);
        let audio = AudioState::new(sender, &config);
        let mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
        let beat = BeatClock::new(audio.clock_handle());
        let events = AudioEvents::new(&audio, 512, seed).unwrap();
        Self {
            events,
            audio,
            mixer,
            beat,
            commands,
            clips: HashMap::new(),
            definitions: HashMap::new(),
        }
    }

    /// A clip named `path`, `frames` long, so a voice's length says which it is.
    pub(super) fn clip(&mut self, path: &str, frames: usize) {
        let handle = Handle::new(AssetId::new());
        acacia_loader::engine::handle_set_loading(&handle);
        acacia_loader::engine::handle_set_loaded(
            &handle,
            AudioClip::buffered(
                vec![0.5; frames].into(),
                48_000,
                1,
                frames as u64,
                frames as f64 / 48_000.0,
            ),
        );
        self.clips.insert(path.to_owned(), handle);
    }

    pub(super) fn event(&mut self, path: &str, definition: AudioEventDefinition) {
        let handle = Handle::new(AssetId::new());
        acacia_loader::engine::handle_set_loading(&handle);
        acacia_loader::engine::handle_set_loaded(&handle, acacia_audio::AudioEvent::from(definition));
        self.definitions.insert(path.to_owned(), handle);
    }

    pub(super) fn tick(&mut self) {
        let clips = &self.clips;
        let definitions = &self.definitions;
        self.events.update(
            &mut self.audio,
            &mut self.mixer,
            &mut self.beat,
            |path| {
                clips
                    .get(path)
                    .cloned()
                    .ok_or_else(|| AudioError::InvalidEvent(path.into()))
            },
            |path| {
                definitions
                    .get(path)
                    .cloned()
                    .ok_or_else(|| AudioError::InvalidEvent(path.into()))
            },
            |path| Err::<Handle<AudioSnapshot>, _>(AudioError::InvalidEvent(path.into())),
        );
    }

    /// Start one instance of `definition` on the next tick.
    pub(super) fn start(&mut self, definition: &Arc<AudioEventDefinition>) -> AudioEventId {
        let id = self.events.create(definition.clone()).unwrap();
        self.events.start(id, Quantization::Immediate).unwrap();
        id
    }

    /// The lengths of the clips the runtime has started since the last asking.
    pub(super) fn played(&mut self) -> Vec<usize> {
        let mut played = Vec::new();
        while let Ok(command) = self.commands.try_recv() {
            if let AudioCommand::PlayVoice { clip_data, .. } = command {
                played.push(clip_data.len());
            }
        }
        played
    }

    pub(super) fn voices(&self) -> Vec<acacia_audio::AudioVoiceInspection> {
        AudioInspection::capture(&self.audio, &self.mixer, Some(&self.events), None).voices
    }
}

/// A silent mono 16-bit clip.
fn wav(frames: u32) -> Vec<u8> {
    let bytes = frames * 2;
    let mut file = Vec::with_capacity(44 + bytes as usize);
    file.extend_from_slice(b"RIFF");
    file.extend_from_slice(&(36 + bytes).to_le_bytes());
    file.extend_from_slice(b"WAVEfmt ");
    file.extend_from_slice(&16u32.to_le_bytes());
    file.extend_from_slice(&1u16.to_le_bytes());
    file.extend_from_slice(&1u16.to_le_bytes());
    file.extend_from_slice(&48_000u32.to_le_bytes());
    file.extend_from_slice(&96_000u32.to_le_bytes());
    file.extend_from_slice(&2u16.to_le_bytes());
    file.extend_from_slice(&16u16.to_le_bytes());
    file.extend_from_slice(b"data");
    file.extend_from_slice(&bytes.to_le_bytes());
    file.resize(44 + bytes as usize, 0);
    file
}

/// The real engine and its plugin, on no device, at the pace the test pumps.
pub(super) struct Stage {
    pub(super) app: App,
    bank: AudioBank,
    files: tempfile::TempDir,
}

impl Stage {
    pub(super) fn new() -> Self {
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_resource(AudioMixerSettings::default());
        app.add_plugin(AudioPlugin::without_output());
        let bank = AudioState::of(&app.world.resource::<Audio>())
            .banks()
            .create("authoring")
            .unwrap();
        Self {
            app,
            bank,
            files: tempfile::tempdir().unwrap(),
        }
    }

    /// Load a clip into the stage's bank, and the reference an event names it by.
    pub(super) fn clip(&self, name: &str, frames: u32) -> String {
        let file = self.files.path().join(format!("{name}.wav"));
        std::fs::write(&file, wav(frames)).unwrap();
        AudioState::of(&self.app.world.resource::<Audio>())
            .banks()
            .load_clip(
                self.bank,
                name,
                StreamSource::Path(Arc::from(file.as_path())),
                AudioBankLoadOptions {
                    codec: AudioCodec::Wav,
                    load_type: AudioClipLoadType::Buffer,
                    max_frames: u64::from(frames),
                },
            )
            .unwrap();
        format!("bank:{}/{name}", self.bank.raw())
    }

    /// Render `frames`, then run the frame that follows.
    pub(super) fn pump(&mut self, frames: usize) {
        AudioState::of(&self.app.world.resource::<Audio>())
            .render(frames)
            .unwrap();
        self.app.update();
    }

    pub(super) fn voices(&self) -> usize {
        let state_audio = self.app.world.resource::<Audio>();
        let state = AudioState::of(&state_audio);
        let mixer = self.app.world.resource::<AudioMixer>();
        AudioInspection::capture(state, &mixer, None, None).voices.len()
    }
}

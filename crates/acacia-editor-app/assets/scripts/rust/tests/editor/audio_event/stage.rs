//! A real engine on manual output, to play what a window saved. A file names its
//! sounds by `project://`, which only an imported project answers, so the one
//! change made to its text is turning those into `bank:` references of sounds
//! whose samples say what is being heard.

use std::f32::consts::FRAC_1_SQRT_2;
use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use acacia_app::App;
use acacia_audio_editor::audio::{
    AudioBankAsset, AudioBankId, AudioBankLoadOptions, AudioClip, AudioClipLoadType, AudioCodec,
    AudioConfig, AudioEventDefinition, AudioEventId, AudioEvents, AudioInspection, AudioMixer,
    AudioNotice, AudioPlugin, AudioState, AudioVoiceInspection, Quantization, SnapshotData,
};
use acacia_audio_editor::document::parse_valid;
use acacia_script_rs::editor::AssetId;

use crate::audio_documents::Documents;

/// Two seconds of a sound, longer than anything that only needs it to last.
pub(in crate::audio_authoring) const LONG: u32 = 96_000;
const RATE: u32 = 48_000;
const BLOCK: usize = 128;

/// A centred mono voice reaches each channel at this much of itself.
const PAN: f32 = FRAC_1_SQRT_2;
/// How far a level may stray while something moves it.
const SWAYING: f32 = 0.005;
/// What a voice's own start ramp takes.
pub(in crate::audio_authoring) const EDGE: usize = 64;

/// Step to the panel titled `title`. The title can land before the panel's
/// document does, so what is done on the panel settles on its controls showing.
pub(in crate::audio_authoring) fn show_panel(editor: &mut Documents, title: &str) {
    const TITLE: &str = "audio-doc-title";
    let ending = format!(" - {title}");
    for _ in 0..32 {
        editor.settle("a panel shows", |editor| !editor.shown(TITLE).is_empty());
        let current = editor.shown(TITLE);
        if current.ends_with(&ending) {
            return;
        }
        editor.click("audio-doc-next-panel");
        editor.settle("the next panel mounts", |editor| {
            editor.shown(TITLE) != current
        });
    }
    panic!("the document has no panel titled {title}");
}

pub(in crate::audio_authoring) fn parse(text: &str) -> AudioEventDefinition {
    parse_valid(text, AudioEventDefinition::validate).unwrap()
}

/// A mono 16-bit file of these samples.
fn wave(samples: &[i16]) -> Vec<u8> {
    let bytes = samples.len() as u32 * 2;
    let mut file = Vec::with_capacity(44 + bytes as usize);
    file.extend_from_slice(b"RIFF");
    file.extend_from_slice(&(36 + bytes).to_le_bytes());
    file.extend_from_slice(b"WAVEfmt ");
    file.extend_from_slice(&16u32.to_le_bytes());
    file.extend_from_slice(&1u16.to_le_bytes());
    file.extend_from_slice(&1u16.to_le_bytes());
    file.extend_from_slice(&RATE.to_le_bytes());
    file.extend_from_slice(&(RATE * 2).to_le_bytes());
    file.extend_from_slice(&2u16.to_le_bytes());
    file.extend_from_slice(&16u16.to_le_bytes());
    file.extend_from_slice(b"data");
    file.extend_from_slice(&bytes.to_le_bytes());
    for sample in samples {
        file.extend_from_slice(&sample.to_le_bytes());
    }
    file
}

/// A sound that holds one level, so a level heard names the sound.
pub(in crate::audio_authoring) fn tone(level: f32, frames: u32) -> Vec<u8> {
    let sample = (level * 32768.0).round() as i16;
    wave(&vec![sample; frames as usize])
}

/// A sound whose every sample is its own frame, so a sample heard names the
/// place in the sound. It lasts as long as a 16-bit sample can count.
pub(in crate::audio_authoring) fn ramp() -> Vec<u8> {
    let samples: Vec<i16> = (0..=i16::MAX).collect();
    wave(&samples)
}

/// The frame of `ramp` a sample of it says, heard at `gain`.
pub(in crate::audio_authoring) fn frame_of(sample: f32, gain: f32) -> f32 {
    sample / gain * 32768.0
}

/// A one-clip event for a bank, on the bus that has it.
fn event_of(clip: &str, bus: &str) -> String {
    format!(
        r#"type = "acacia.audio.audioevent"
name = "sound"
bus = "{bus}"
priority = 128
max_instances = 32
stealing = "oldest"

[instrument]
type = "single"
clip = "{clip}"
"#
    )
}

pub(in crate::audio_authoring) struct Stage {
    pub(in crate::audio_authoring) app: App,
    bank: AudioBankId,
}

impl Stage {
    pub(in crate::audio_authoring) fn new() -> Self {
        Self::with(AudioConfig::default())
    }

    /// An engine with the mixer of `config`, as a game would build one.
    pub(in crate::audio_authoring) fn with(config: AudioConfig) -> Self {
        let mut app = App::new();
        app.add_plugin(acacia_loader::AssetLoaderPlugin);
        app.add_resource(AudioConfig {
            sample_rate: RATE,
            ..config
        });
        app.add_plugin(AudioPlugin::without_output());
        let bank = app
            .world
            .resource::<AudioState>()
            .banks()
            .create("authoring")
            .unwrap();
        Self { app, bank }
    }

    fn reference(&self, name: &str) -> String {
        format!("bank:{}/{name}", self.bank.0)
    }

    /// Put a snapshot in the bank, and say how a state names it.
    pub(in crate::audio_authoring) fn snapshot(&self, name: &str, text: &str) -> String {
        let snapshot = parse_valid(text, SnapshotData::validate).unwrap();
        self.app
            .world
            .resource::<AudioState>()
            .banks()
            .insert(
                self.bank,
                name,
                AudioBankAsset::Snapshot(AssetId::new(), Arc::new(snapshot)),
            )
            .unwrap();
        self.reference(name)
    }

    /// Put a sound in the bank, and say how an event names it.
    pub(in crate::audio_authoring) fn sound(&self, name: &str, file: &[u8]) -> String {
        self.app
            .world
            .resource::<AudioState>()
            .banks()
            .load_clip_bytes(
                self.bank,
                name,
                file,
                AudioBankLoadOptions {
                    codec: AudioCodec::Wav,
                    load_type: AudioClipLoadType::Buffer,
                    max_frames: u64::from(LONG),
                },
            )
            .unwrap();
        self.reference(name)
    }

    /// Put an event in the bank, and say how another event names it.
    pub(in crate::audio_authoring) fn event(&self, name: &str, text: &str) -> String {
        self.app
            .world
            .resource::<AudioState>()
            .banks()
            .insert(
                self.bank,
                name,
                AudioBankAsset::Event(AssetId::new(), Arc::new(parse(text))),
            )
            .unwrap();
        self.reference(name)
    }

    /// A sound that holds one level for as long as it matters.
    pub(in crate::audio_authoring) fn tone_clip(&self, name: &str, level: f32) -> String {
        self.sound(name, &tone(level, LONG))
    }

    /// An event of its own that holds one level for as long as it matters.
    pub(in crate::audio_authoring) fn tone_event(&self, name: &str, level: f32) -> String {
        self.tone_event_of(name, level, LONG)
    }

    /// An event of its own that holds one level for this many frames.
    pub(in crate::audio_authoring) fn tone_event_of(
        &self,
        name: &str,
        level: f32,
        frames: u32,
    ) -> String {
        let clip = self.sound(&format!("{name}-clip"), &tone(level, frames));
        self.event(name, &event_of(&clip, "Master"))
    }

    pub(in crate::audio_authoring) fn events(&mut self) -> &mut AudioEvents {
        self.app.world.resource_mut::<AudioEvents>()
    }

    /// An instance of the event `text` says, not yet started.
    pub(in crate::audio_authoring) fn create(&mut self, text: &str) -> AudioEventId {
        let definition = Arc::new(parse(text));
        self.events().create(definition).unwrap()
    }

    /// Start `text` and wait until the engine holds `voices` voices, none of
    /// which has been rendered yet.
    pub(in crate::audio_authoring) fn start(&mut self, text: &str, voices: usize) -> AudioEventId {
        let id = self.create(text);
        self.events().start(id, Quantization::Immediate).unwrap();
        self.settle_voices(voices);
        id
    }

    /// Run frames with no time passing until the engine holds `voices` voices.
    pub(in crate::audio_authoring) fn settle_voices(&mut self, voices: usize) {
        let held = (0..1000).any(|_| {
            self.app.update();
            std::thread::sleep(Duration::from_millis(1));
            self.voices().len() == voices
        });
        assert!(held, "wanted {voices} voices, have {:?}", self.voices());
    }

    /// Run frames until the programmer instrument `id` has asked for its sound.
    pub(in crate::audio_authoring) fn await_programmer_request(&mut self, id: AudioEventId) {
        let asked = (0..1000).any(|_| {
            self.app.update();
            std::thread::sleep(Duration::from_millis(1));
            self.app
                .world
                .read_events::<AudioNotice>()
                .is_some_and(|notices| {
                    notices.iter().any(|notice| {
                        matches!(notice, AudioNotice::ProgrammerRequest { event, .. } if *event == id)
                    })
                })
        });
        assert!(asked, "the instrument never asked for its sound");
    }

    /// Answer the request of `id` with the bank's sound `name`.
    pub(in crate::audio_authoring) fn answer_programmer(&mut self, id: AudioEventId, name: &str) {
        let clip = self
            .app
            .world
            .resource::<AudioState>()
            .banks()
            .asset::<AudioClip>(self.bank, name)
            .unwrap()
            .get()
            .unwrap();
        self.events().set_programmer_clip(id, &clip).unwrap();
    }

    pub(in crate::audio_authoring) fn voices(&self) -> Vec<AudioVoiceInspection> {
        let state = self.app.world.resource::<AudioState>();
        let mixer = self.app.world.resource::<AudioMixer>();
        AudioInspection::capture(&state, &mixer, None, None).voices
    }

    /// Render `frames` in the blocks a game would, and say what a centred mono
    /// sound had to hold for its left channel to hear each one.
    pub(in crate::audio_authoring) fn play(&mut self, frames: usize) -> Vec<f32> {
        let mut heard = Vec::with_capacity(frames);
        while heard.len() < frames {
            let block = BLOCK.min(frames - heard.len());
            let output = self
                .app
                .world
                .resource::<AudioState>()
                .render(block)
                .unwrap();
            heard.extend(output.as_chunks::<2>().0.iter().map(|frame| frame[0] / PAN));
            self.app.update();
        }
        heard
    }

    /// The level the mix has come to rest on after `frames`.
    pub(in crate::audio_authoring) fn rest(&mut self, frames: usize) -> f32 {
        *self.play(frames).last().unwrap()
    }
}

/// Whether two levels are the same to a listener.
pub(in crate::audio_authoring) fn near(heard: f32, wanted: f32) -> bool {
    (heard - wanted).abs() < 0.002
}

#[track_caller]
pub(in crate::audio_authoring) fn assert_level(heard: f32, wanted: f32, what: &str) {
    assert!(
        near(heard, wanted),
        "{what}: heard {heard}, wanted {wanted}"
    );
}

/// Each sample `frame` on from `from` is what `wanted` says, to the tolerance a
/// moving level is held to.
#[track_caller]
pub(in crate::audio_authoring) fn assert_follows(
    heard: &[f32],
    from: usize,
    frames: usize,
    wanted: impl Fn(usize) -> f32,
) {
    for frame in EDGE..frames {
        let (heard, wanted) = (heard[from + frame], wanted(frame));
        assert!(
            (heard - wanted).abs() < SWAYING,
            "frame {frame}: heard {heard}, wanted {wanted}"
        );
    }
}

/// Where a level that fell and has started back up leaves its lowest.
pub(in crate::audio_authoring) fn rises_from(heard: &[f32]) -> usize {
    let lowest = heard.iter().copied().fold(f32::INFINITY, f32::min);
    heard
        .iter()
        .rposition(|sample| *sample <= lowest + 0.0005)
        .unwrap()
}

/// Every frame of `frames` holds `wanted`.
#[track_caller]
pub(in crate::audio_authoring) fn assert_holds(
    heard: &[f32],
    frames: Range<usize>,
    wanted: f32,
    what: &str,
) {
    assert!(frames.start < frames.end, "{what}: no frames");
    for frame in frames {
        assert_level(heard[frame], wanted, &format!("{what}, frame {frame}"));
    }
}

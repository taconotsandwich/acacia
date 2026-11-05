//! The engine a window test plays what it saved in: the kind the preview runs, on
//! no device, reading its output a block at a time as a device would ask for it.

use std::f32::consts::FRAC_1_SQRT_2;
use std::sync::Arc;
use std::time::Duration;

use acacia_app::App;
use acacia_audio_editor::audio::stream::source::StreamSource;
use acacia_audio_editor::audio::{
    AudioBankAsset, AudioBankId, AudioBankLoadOptions, AudioClipLoadType, AudioCodec, AudioConfig,
    AudioEventDefinition, AudioEventId, AudioEvents, AudioInspection, AudioMixer, AudioNotice,
    AudioPlugin, AudioState, BeatClock, Quantization,
};
use acacia_audio_editor::document::parse_valid;
use acacia_script_rs::editor::AssetId;

const BLOCK: usize = 256;

/// `text` as the loader takes it: the runtime refuses what it would not play.
pub(in crate::audio_authoring) fn parse(text: &str) -> AudioEventDefinition {
    parse_valid(text, AudioEventDefinition::validate).unwrap()
}

/// A mono 16-bit clip whose every sample holds its own frame, so the output says
/// which frame of the clip played at each sample.
pub(in crate::audio_authoring) fn ramp(frames: u32) -> Vec<u8> {
    assert!(frames <= i16::MAX as u32);
    wav(&(0..frames).map(|frame| frame as i16).collect::<Vec<_>>())
}

/// A mono 16-bit file at the engine's rate holding `samples`.
pub(in crate::audio_authoring) fn wav(samples: &[i16]) -> Vec<u8> {
    let bytes = samples.len() as u32 * 2;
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
    for sample in samples {
        file.extend_from_slice(&sample.to_le_bytes());
    }
    file
}

pub(in crate::audio_authoring) struct Stage {
    pub(in crate::audio_authoring) app: App,
    pub(in crate::audio_authoring) bank: AudioBankId,
    files: tempfile::TempDir,
    /// The clip frame heard at each rendered sample.
    pub(in crate::audio_authoring) heard: Vec<u32>,
    /// Each marker's document index and the sample it fired on.
    pub(in crate::audio_authoring) markers: Vec<(u32, u64)>,
}

impl Stage {
    pub(in crate::audio_authoring) fn new() -> Self {
        let mut app = App::new();
        app.add_plugin(acacia_loader::AssetLoaderPlugin);
        app.add_resource(AudioConfig {
            sample_rate: 48_000,
            ..Default::default()
        });
        app.add_plugin(AudioPlugin::without_output());
        let bank = app
            .world
            .resource::<AudioState>()
            .banks()
            .create("authoring")
            .unwrap();
        Self {
            app,
            bank,
            files: tempfile::tempdir().unwrap(),
            heard: Vec::new(),
            markers: Vec::new(),
        }
    }

    /// Load `file` into the stage's bank, and the reference an event names it by.
    pub(in crate::audio_authoring) fn clip_of(&self, name: &str, file: &[u8]) -> String {
        let path = self.files.path().join(format!("{name}.wav"));
        std::fs::write(&path, file).unwrap();
        self.app
            .world
            .resource::<AudioState>()
            .banks()
            .load_clip(
                self.bank,
                name,
                StreamSource::Path(Arc::from(path.as_path())),
                AudioBankLoadOptions {
                    codec: AudioCodec::Wav,
                    load_type: AudioClipLoadType::Buffer,
                    max_frames: u64::from((file.len() as u32 - 44) / 2),
                },
            )
            .unwrap();
        format!("bank:{}/{name}", self.bank.0)
    }

    pub(in crate::audio_authoring) fn clip(&self, name: &str, frames: u32) -> String {
        self.clip_of(name, &ramp(frames))
    }

    /// An event in the stage's bank, and the reference that names it.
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
        format!("bank:{}/{name}", self.bank.0)
    }

    pub(in crate::audio_authoring) fn events(&mut self) -> &mut AudioEvents {
        self.app.world.resource_mut::<AudioEvents>()
    }

    pub(in crate::audio_authoring) fn set_bpm(&mut self, bpm: f64) {
        self.app
            .world
            .resource_mut::<BeatClock>()
            .set_bpm(bpm)
            .unwrap();
    }

    pub(in crate::audio_authoring) fn voices(&self) -> usize {
        let state = self.app.world.resource::<AudioState>();
        let mixer = self.app.world.resource::<AudioMixer>();
        AudioInspection::capture(&state, &mixer, None, None)
            .voices
            .len()
    }

    /// Start what the document saved, at the engine's first sample.
    pub(in crate::audio_authoring) fn play(&mut self, saved: &str) -> AudioEventId {
        let definition = Arc::new(parse(saved));
        let id = {
            let events = self.events();
            let id = events.create(definition).unwrap();
            events.start(id, Quantization::Immediate).unwrap();
            id
        };
        for _ in 0..1000 {
            self.app.update();
            if self.voices() == 1 {
                return id;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("the saved event started no voice");
    }

    /// Run a frame of the app, without rendering, and collect its notices.
    pub(in crate::audio_authoring) fn update(&mut self) {
        self.app.update();
        let Some(notices) = self.app.world.read_events::<AudioNotice>() else {
            return;
        };
        for notice in notices.iter() {
            if let AudioNotice::Marker {
                marker, dsp_sample, ..
            } = notice
            {
                self.markers.push((*marker, *dsp_sample));
            }
        }
    }

    /// Render `frames` a block at a time, reading each block as clip frames.
    pub(in crate::audio_authoring) fn render(&mut self, frames: usize) {
        let output = self.output(frames);
        self.heard.extend(
            output
                .as_chunks::<2>()
                .0
                .iter()
                .map(|frame| (frame[0] / FRAC_1_SQRT_2 * 32768.0).round() as u32),
        );
    }

    /// Render `frames` a block at a time, and the interleaved stereo they make.
    pub(in crate::audio_authoring) fn output(&mut self, frames: usize) -> Vec<f32> {
        let mut output = Vec::with_capacity(frames * 2);
        let mut left = frames;
        while left > 0 {
            let block = left.min(BLOCK);
            let rendered = self
                .app
                .world
                .resource::<AudioState>()
                .render(block)
                .unwrap();
            output.extend_from_slice(&rendered);
            self.update();
            left -= block;
        }
        // A notice written in one frame is read in the next.
        self.update();
        output
    }

    /// The sample where playback stopped following the clip, and where it went.
    pub(in crate::audio_authoring) fn first_jump(&self, after: usize) -> (usize, u32) {
        (after + 1..self.heard.len())
            .find(|sample| self.heard[*sample] != self.heard[*sample - 1] + 1)
            .map(|sample| (sample, self.heard[sample]))
            .expect("playback followed the clip")
    }
}

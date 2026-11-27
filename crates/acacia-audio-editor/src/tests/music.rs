//! The music panels, proved on the text they save.

#[path = "music/matrix.rs"]
mod matrix;
#[path = "music/playlist.rs"]
mod playlist;
#[path = "music/rows.rs"]
mod rows;
#[path = "music/schedule.rs"]
mod schedule;
#[path = "music/segment.rs"]
mod segment;
#[path = "music/stinger.rs"]
mod stinger;
#[path = "music/strip.rs"]
mod strip;

use std::f32::consts::FRAC_1_SQRT_2;
use std::sync::Arc;

use acacia_app::App;
use acacia_audio::{
    AudioBankId, AudioBankLoadOptions, AudioClipLoadType, AudioCodec, AudioConfig,
    AudioEventDefinition, AudioEventId, AudioEvents, AudioInspection, AudioMixer, AudioNotice,
    AudioState, BeatClock, Quantization,
};
use acacia_audio_codec::stream::source::StreamSource;

use acacia_audio_session_editor::document::{document_table, merge_document, parse_valid};
use acacia_audio_session_editor::output::PreviewOutput;

const BLOCK: usize = 256;

/// An event as a person wrote it, playing `clip`.
pub(super) fn event_playing(clip: &str) -> String {
    format!(
        "# Authored by hand.\ntype = \"acacia.audio.audioevent\"\nname = \"step\"\nbus = \"Master\"\npriority = 128\nmax_instances = 32\nstealing = \"oldest\"\n\n[instrument]\ntype = \"single\"\nclip = \"{clip}\"\n"
    )
}

/// `text` as the loader takes it: the runtime refuses what it would not play.
pub(super) fn parse(text: &str) -> AudioEventDefinition {
    parse_valid(text, AudioEventDefinition::validate).unwrap()
}

/// `text` after `edit`, by the same merge a document stage makes.
pub(super) fn authored(text: &str, edit: impl FnOnce(&mut AudioEventDefinition)) -> String {
    let before: AudioEventDefinition = toml::from_str(text).unwrap();
    let mut after = before.clone();
    edit(&mut after);
    merge_document(
        text,
        &document_table(&before).unwrap(),
        &document_table(&after).unwrap(),
    )
    .unwrap()
}

/// A mono 16-bit clip whose every sample holds its own frame, so the output says
/// which frame of the clip played at each sample.
fn ramp(frames: u32) -> Vec<u8> {
    assert!(frames <= i16::MAX as u32);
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
    for frame in 0..frames {
        file.extend_from_slice(&(frame as i16).to_le_bytes());
    }
    file
}

/// The engine the preview runs, on the manual output, with what it played so far.
pub(super) struct Stage {
    pub(super) app: App,
    bank: AudioBankId,
    files: tempfile::TempDir,
    /// The clip frame heard at each rendered sample.
    pub(super) heard: Vec<u32>,
    /// Each marker's document index and the sample it fired on.
    pub(super) markers: Vec<(u32, u64)>,
}

impl Stage {
    pub(super) fn new() -> Self {
        let app = PreviewOutput::Manual.engine(AudioConfig {
            sample_rate: 48_000,
            ..Default::default()
        });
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

    /// Load a ramp into the stage's bank, and the reference an event names it by.
    pub(super) fn ramp(&self, name: &str, frames: u32) -> String {
        let file = self.files.path().join(format!("{name}.wav"));
        std::fs::write(&file, ramp(frames)).unwrap();
        self.app
            .world
            .resource::<AudioState>()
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
        format!("bank:{}/{name}", self.bank.0)
    }

    pub(super) fn events(&mut self) -> impl std::ops::DerefMut<Target = AudioEvents> + '_ {
        self.app.world.resource_mut::<AudioEvents>()
    }

    pub(super) fn set_bpm(&mut self, bpm: f64) {
        self.app
            .world
            .resource_mut::<BeatClock>()
            .set_bpm(bpm)
            .unwrap();
    }

    fn voices(&self) -> usize {
        let state = self.app.world.resource::<AudioState>();
        let mixer = self.app.world.resource::<AudioMixer>();
        AudioInspection::capture(&state, &mixer, None, None)
            .voices
            .len()
    }

    /// Start what the document saved, at the engine's first sample.
    pub(super) fn play(&mut self, saved: &str) -> AudioEventId {
        let definition = Arc::new(parse(saved));
        let id = {
            let mut events = self.events();
            let id = events.create(definition).unwrap();
            events.start(id, Quantization::Immediate).unwrap();
            id
        };

        acacia_benchmark_support::wait_until("the event started no voice", None, || {
            self.app.update();
            if self.voices() == 1 {
                return Some(id);
            }

            None
        })
    }

    /// Run a frame of the app, without rendering, and collect its notices.
    pub(super) fn update(&mut self) {
        self.app.update();
        self.collect();
    }

    fn collect(&mut self) {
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

    /// Render `frames` a block at a time, as a device would ask for them.
    pub(super) fn render(&mut self, frames: usize) {
        let mut left = frames;
        while left > 0 {
            let block = left.min(BLOCK);
            let output = self
                .app
                .world
                .resource::<AudioState>()
                .render(block)
                .unwrap();
            self.heard.extend(
                output
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|frame| (frame[0] / FRAC_1_SQRT_2 * 32768.0).round() as u32),
            );
            self.update();
            left -= block;
        }
        // A notice written in one frame is read in the next.
        self.update();
    }

    /// The sample where playback stopped following the clip, and where it went.
    pub(super) fn first_jump(&self, after: usize) -> (usize, u32) {
        (after + 1..self.heard.len())
            .find(|sample| self.heard[*sample] != self.heard[*sample - 1] + 1)
            .map(|sample| (sample, self.heard[sample]))
            .expect("playback followed the clip")
    }
}

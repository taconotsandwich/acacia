//! A bus's analyzers, started by a live edit and read back from the inspection
//! the way a client reads it: over the session, through JSON.

use acacia_audio_analysis::{AudioSpectrumOptions, AudioSpectrumSnapshot, AudioSpectrumWindow};
use acacia_audio_clock::AudioFade;
#[cfg(feature = "analysis")]
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::{AudioBusId, AudioVoiceId, clip::AudioClip};
use acacia_audio_device::{Audio, AudioMixer, AudioState};
#[cfg(test)]
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::mixer::state::delivery::MixerDeliveryInternal;
use acacia_audio_mixer::{command::AudioCommand, config::AudioMixerSettings, state::options::AudioPlayOptions};
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use std::f32::consts::{FRAC_1_SQRT_2, PI};
use std::sync::Arc;

use acacia_ecs::World;
use acacia_inspection::{InspectionRegistry, InspectionRequest, PlaySessionId};
use serde_json::json;

use crate::*;

const RATE: usize = 48_000;
const BLOCK: usize = 480;
/// A bin center of a 2048 sample window, and 32 samples to the cycle.
const TONE_HZ: f32 = 1500.0;
const MASTER: AudioBusId = AudioBusId::MASTER;

struct Game {
    world: World,
    engine: MixerEngine,
    receiver: crossbeam_channel::Receiver<AudioCommand>,
    registry: InspectionRegistry,
    session: PlaySessionId,
    runtime: u64,
}

impl Game {
    fn new() -> Self {
        let config = AudioMixerSettings {
            buffer_size: 1024,
            ..Default::default()
        };
        let (sender, receiver) = crossbeam_channel::bounded(64);
        let audio = AudioState::new(sender, &config);
        let mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
        let mut engine = MixerEngine::new_from_config(&config);
        engine.clock = audio.clock_handle();
        let mut world = World::new();
        world.insert_resource(audio.into_audio());
        world.insert_resource(mixer);
        acacia_inspection::register_provider(
            &mut world,
            acacia_inspection::InspectionProviderFactory(crate::inspection::audio_inspection_provider),
        );
        let registry = InspectionRegistry::from_world(&world);
        let session = PlaySessionId::fresh();
        let mut game = Self {
            world,
            engine,
            receiver,
            registry,
            session,
            runtime: 0,
        };
        game.runtime = game.inspect_with_runtime().0;
        game
    }

    fn inspect_with_runtime(&self) -> (u64, AudioInspection) {
        let reply = self
            .registry
            .answer_capture(
                Some(self.session),
                1,
                InspectionRequest {
                    session: self.session,
                    domain: AUDIO_INSPECTION_DOMAIN.to_owned(),
                    query: Vec::new(),
                },
                &self.world,
            )
            .unwrap();
        decode_audio_inspection_record(&reply.records[0]).unwrap()
    }

    fn edit(&mut self, edit: serde_json::Value) -> Result<(u64, AudioInspection, AudioLiveEditResult), String> {
        let edit: AudioLiveEdit = serde_json::from_value(json!({"operation": "mix", "edit": edit})).unwrap();
        let query = encode_scoped_audio_edit(self.runtime, &edit).unwrap();
        let reply = self
            .registry
            .answer_command(
                Some(self.session),
                2,
                InspectionRequest {
                    session: self.session,
                    domain: AUDIO_INSPECTION_DOMAIN.to_owned(),
                    query,
                },
                &mut self.world,
            )
            .map_err(|err| err.to_string())?;
        decode_audio_command_records(&reply.records).map_err(|err| err.to_string())
    }

    fn accept(&mut self, edit: serde_json::Value) {
        let (_, _, result) = self.edit(edit).unwrap();
        assert!(matches!(result, AudioLiveEditResult::Accepted));
    }

    fn inspect(&self) -> AudioInspection {
        self.inspect_with_runtime().1
    }

    fn reading(&self, bus: AudioBusId) -> BusAnalysisInspection {
        self.inspect()
            .mix
            .expect("an analyzer runs")
            .analysis
            .into_iter()
            .find(|reading| reading.bus == bus)
            .expect("the bus is listed")
    }

    fn render(&mut self, frames: usize) {
        let mut left = frames;
        while left > 0 {
            let block = left.min(BLOCK);
            while let Ok(command) = self.receiver.try_recv() {
                self.engine.apply_command(command).unwrap();
            }
            self.engine.prepare_delivery_render(block).unwrap();
            let mut output = vec![0.0; block * 2];
            self.engine.render(&mut output, block, 2, RATE as u32);
            self.engine.advance_clock(block as u64);
            left -= block;
        }
    }

    /// A centered, looping sine whose loop lands on a whole cycle.
    fn tone(&mut self, hz: f32, level: f32) -> AudioVoiceId {
        let frames = RATE / 5;
        let samples: Vec<f32> = (0..frames)
            .map(|frame| level * (2.0 * PI * hz * frame as f32 / RATE as f32).sin())
            .collect();
        let clip = AudioClip::buffered(
            Arc::from(samples),
            RATE as u32,
            1,
            frames as u64,
            frames as f64 / RATE as f64,
        );
        let options = AudioPlayOptions {
            looping: true,
            ..Default::default()
        };
        AudioState::of_mut(&mut self.world.resource_mut::<Audio>())
            .play(&clip, &options)
            .unwrap()
    }
}

fn close(actual: f32, expected: f32, within: f32) {
    assert!((actual - expected).abs() < within, "{actual} against {expected}");
}

#[test]
fn a_silent_game_without_analyzers_has_no_section_on_the_wire() {
    let game = Game::new();
    let snapshot = game.inspect();
    assert!(snapshot.mix.is_none());
    let text = serde_json::to_value(&snapshot).unwrap();
    assert_eq!(text["mix"], serde_json::Value::Null);
}

#[test]
fn a_section_without_analyzers_keeps_its_old_shape() {
    let mut game = Game::new();
    game.tone(TONE_HZ, 0.5);
    game.render(BLOCK);
    let mix = game.inspect().mix.expect("a voice sounds");
    assert!(mix.analysis.is_empty());
    let text = serde_json::to_value(&mix).unwrap();
    assert!(text.get("analysis").is_none(), "{text}");
    // A client older than the field, or a peer that leaves it out, still reads.
    let old = json!({"voices": []});
    let read: MixInspection = serde_json::from_value(old).unwrap();
    assert!(read.analysis.is_empty());
}

#[test]
fn a_known_tone_reads_its_loudness_and_true_peak_on_the_wire() {
    let mut game = Game::new();
    game.accept(json!({"operation": "start_loudness", "bus": 0}));
    let quiet = game.reading(MASTER);
    assert!(quiet.loudness_running);
    assert!(!quiet.spectrum_running);
    assert_eq!(quiet.loudness, None, "No block has been measured yet");

    game.tone(1000.0, 0.5);
    game.render(RATE);
    let loudness = game.reading(MASTER).loudness.expect("a second was measured");
    // The pan law leaves each channel at -9.03 dB, and the K-weighting of two
    // equal channels at 1 kHz reads that as the same number of LUFS.
    let level = 20.0 * (0.5 * FRAC_1_SQRT_2).log10();
    close(loudness.momentary_lufs.expect("400 ms passed"), level, 0.3);
    close(loudness.true_peak_dbtp.expect("it sounded"), level, 0.3);
    assert_eq!(loudness.sample_rate, RATE as u32);
    assert!(loudness.sequence >= 9, "{}", loudness.sequence);
    assert_eq!(loudness.dsp_sample % 4800, 0, "{}", loudness.dsp_sample);
}

#[test]
fn nothing_measured_is_null_on_the_wire_and_none_when_read_back() {
    let mut game = Game::new();
    game.accept(json!({"operation": "start_loudness", "bus": 0}));
    game.render(RATE / 2);
    let snapshot = game.inspect();
    let text = serde_json::to_value(&snapshot).unwrap();
    let row = &text["mix"]["analysis"][0]["loudness"];
    assert_eq!(row["integrated_lufs"], serde_json::Value::Null, "{row}");
    assert_eq!(row["true_peak_dbtp"], serde_json::Value::Null, "{row}");
    let loudness = game.reading(MASTER).loudness.unwrap();
    assert_eq!(loudness.integrated_lufs, None);
    assert_eq!(loudness.true_peak_dbtp, None);
    assert!(loudness.sequence > 0);
}

#[test]
fn reset_forgets_what_was_heard_and_stop_removes_the_row() {
    let mut game = Game::new();
    game.accept(json!({"operation": "start_loudness", "bus": 0}));
    game.render(BLOCK);
    let voice = game.tone(1000.0, 0.5);
    game.render(RATE);
    let heard = game.reading(MASTER).loudness.unwrap();
    assert!(heard.max_momentary_lufs.is_some());

    AudioState::of_mut(&mut game.world.resource_mut::<Audio>())
        .stop(voice, AudioFade::IMMEDIATE)
        .unwrap();
    game.render(BLOCK);
    game.accept(json!({"operation": "reset_loudness", "bus": 0}));
    game.render(4800);
    let reset = game.reading(MASTER).loudness.unwrap();
    assert!(reset.sequence > heard.sequence);
    assert_eq!(reset.max_momentary_lufs, None, "{reset:?}");
    assert_eq!(reset.true_peak_dbtp, None, "{reset:?}");

    game.accept(json!({"operation": "stop_loudness", "bus": 0}));
    game.render(BLOCK);
    assert!(game.inspect().mix.is_none());
}

#[test]
fn an_edit_on_a_bus_that_is_not_there_is_refused() {
    let mut game = Game::new();
    assert!(game.edit(json!({"operation": "start_loudness", "bus": 99})).is_err());
}

#[cfg(feature = "analysis")]
mod spectrum {
    use super::*;

    fn start(game: &mut Game, options: AudioSpectrumOptions) {
        game.accept(json!({"operation": "start_spectrum", "bus": 0, "options": options}));
    }

    #[test]
    fn a_known_tone_reads_its_frequency_and_level_on_the_wire() {
        let mut game = Game::new();
        start(
            &mut game,
            AudioSpectrumOptions {
                window: AudioSpectrumWindow::Rectangular,
                ..Default::default()
            },
        );
        let waiting = game.reading(MASTER);
        assert!(waiting.spectrum_running);
        assert_eq!(waiting.spectrum, None);

        game.tone(TONE_HZ, 0.5);
        game.render(8192);
        let spectrum = game.reading(MASTER).spectrum.expect("a hop has passed");
        let (band, magnitude) = spectrum.strongest().unwrap();
        let [low, high] = spectrum.band_hz(band);
        assert!(low <= TONE_HZ && TONE_HZ <= high, "{low}..{high}");
        close(magnitude, 0.5 * FRAC_1_SQRT_2, 1e-3);
        close(spectrum.rms, 0.5 * FRAC_1_SQRT_2 * FRAC_1_SQRT_2, 1e-3);
        assert_eq!(spectrum.window_size, 2048);
        assert_eq!(spectrum.sample_rate, RATE as u32);
        assert_eq!(spectrum.bins_per_band, 3);
        assert_eq!(spectrum.bands.len(), 342);
    }

    #[test]
    fn a_narrow_range_keeps_every_bin_and_its_place() {
        let mut game = Game::new();
        start(
            &mut game,
            AudioSpectrumOptions {
                window: AudioSpectrumWindow::Rectangular,
                min_hz: 1000.0,
                max_hz: Some(2000.0),
                ..Default::default()
            },
        );
        game.tone(TONE_HZ, 0.5);
        game.render(8192);
        let spectrum = game.reading(MASTER).spectrum.unwrap();
        assert_eq!(spectrum.bins_per_band, 1);
        assert_eq!(spectrum.first_bin, 43);
        let (band, _) = spectrum.strongest().unwrap();
        assert_eq!(spectrum.band_hz(band), [TONE_HZ, TONE_HZ]);
    }

    #[test]
    fn the_longest_window_stays_small_on_the_wire() {
        let mut game = Game::new();
        start(
            &mut game,
            AudioSpectrumOptions {
                window_size: 16_384,
                window: AudioSpectrumWindow::Rectangular,
                ..Default::default()
            },
        );
        game.tone(TONE_HZ, 0.5);
        game.render(32_768);
        let reading = game.reading(MASTER);
        let spectrum = reading.spectrum.as_ref().unwrap();
        assert!(spectrum.bands.len() <= MAX_SPECTRUM_BANDS);
        assert_eq!(spectrum.bins_per_band, 17);
        let (band, magnitude) = spectrum.strongest().unwrap();
        let [low, high] = spectrum.band_hz(band);
        assert!(low <= TONE_HZ && TONE_HZ <= high, "{low}..{high}");
        close(magnitude, 0.5 * FRAC_1_SQRT_2, 1e-3);
        let bytes = serde_json::to_vec(&reading).unwrap().len();
        assert!(bytes < 16 * 1024, "{bytes} bytes for one bus");
    }

    #[test]
    fn a_broken_reading_cannot_break_the_snapshot() {
        let snapshot = AudioSpectrumSnapshot {
            magnitudes: vec![0.25, f32::NAN, f32::INFINITY],
            rms: f32::NAN,
            window_size: 4,
            sample_rate: 48_000,
            ..Default::default()
        };
        let reading = SpectrumInspection::from(&snapshot);
        assert_eq!(reading.bands, [0.25, 0.0, 0.0]);
        assert_eq!(reading.rms, 0.0);
    }

    #[test]
    fn stop_removes_the_row_and_silence_removes_the_section() {
        let mut game = Game::new();
        start(&mut game, AudioSpectrumOptions::default());
        game.render(4096);
        assert!(game.reading(MASTER).spectrum.is_some());
        game.accept(json!({"operation": "stop_spectrum", "bus": 0}));
        game.render(BLOCK);
        assert!(game.inspect().mix.is_none());
    }
}

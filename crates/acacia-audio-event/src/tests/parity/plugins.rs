//! Plug-ins the way a Wwise project uses them: a mastering chain, an expander
//! and a Harmonizer inserted on the bus a sound plays through, wind whose speed
//! the game drives, and an impact the game strikes on a collision.

use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_event_model::Instrument;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_source_graph::engine::SourceGraphDefinitionInternal as _;
use std::f64::consts::TAU;

use super::*;
use acacia_audio_core::AudioMemory;
use acacia_audio_device::{source_graph::AudioSourceGraphDefinition, source_graph::SourceGraphNodeKind};
use acacia_audio_effects::effects::AudioEffectKind;
use acacia_audio_effects::{effects::AudioEffectConfig, effects::DynamicsBandConfig};
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_source_graph::{
    AudioGraphPin, AudioGraphSignal, AudioGraphValue, AudioSourceGraph, AudioSourceGraphOptions, ModalMode,
    ModalOptions, WindOptions,
};

const RATE: f64 = 48_000.0;
/// Past the Harmonizer's latency and its analysis windows.
const SETTLE: usize = 16_384;
const MEASURED: usize = 65_536;

/// A sine of `amplitude` at `hertz`, long enough for every measurement here.
fn sine(h: &mut Harness, path: &str, hertz: f64, amplitude: f32) {
    let frames = SETTLE + MEASURED + 4_800;
    let samples: Vec<f32> = (0..frames)
        .map(|frame| amplitude * (TAU * hertz * frame as f64 / RATE).sin() as f32)
        .collect();
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(
        &handle,
        AudioClip::buffered(samples.into(), 48_000, 1, frames as u64, frames as f64 / RATE),
    );
    h.clips.insert(path.into(), handle);
}

/// The amplitude of the `hertz` component of `samples` under a Hann window.
fn amplitude_at(samples: &[f32], hertz: f64) -> f64 {
    let size = samples.len() as f64;
    let (mut real, mut imaginary, mut window_sum) = (0.0, 0.0, 0.0);
    for (index, sample) in samples.iter().enumerate() {
        let window = 0.5 - 0.5 * (TAU * index as f64 / size).cos();
        let phase = TAU * hertz * index as f64 / RATE;
        real += f64::from(*sample) * window * phase.cos();
        imaginary -= f64::from(*sample) * window * phase.sin();
        window_sum += window;
    }
    2.0 * real.hypot(imaginary) / window_sum
}

/// The mean amplitude of the `hertz` component over windows short enough that
/// a pitch within the Harmonizer's own 0.1% still reads at full level.
fn amplitude_over(samples: &[f32], hertz: f64) -> f64 {
    let (windows, _) = samples.as_chunks::<8_192>();
    let count = windows.len() as f64;
    windows.iter().map(|window| amplitude_at(window, hertz)).sum::<f64>() / count
}

fn left(output: &[f32]) -> Vec<f32> {
    output.iter().step_by(2).copied().collect()
}

fn rising_crossings(samples: &[f32]) -> usize {
    samples
        .windows(2)
        .filter(|pair| pair[0] <= 0.0 && pair[1] > 0.0)
        .count()
}

fn rms(samples: &[f32]) -> f64 {
    let energy: f64 = samples.iter().map(|sample| f64::from(*sample).powi(2)).sum();
    (energy / samples.len() as f64).sqrt()
}

/// A sine of `amplitude` at `hertz` played on `bus` through `effects`, heard on
/// the left once everything has settled.
fn through(bus: &str, effects: Vec<AudioEffectConfig>, hertz: f64, amplitude: f32) -> Vec<f32> {
    let mut config = AudioMixerSettings::default();
    config
        .buses
        .iter_mut()
        .find(|config| config.name == bus)
        .expect("a default bus")
        .effects = effects;
    let mut h = Harness::with_config(config, 256);
    sine(&mut h, "tone", hertz, amplitude);
    let mut data = named("tone", Instrument::Single { clip: "tone".into() });
    data.bus = bus.into();
    begin(&mut h, Arc::new(data));
    frame(&mut h);
    left(&play(&mut h, SETTLE + MEASURED, 512)).split_off(SETTLE)
}

fn db(amplitude: f64) -> f64 {
    20.0 * amplitude.log10()
}

/// Six EQ bands and four dynamics bands, of which the music uses the sub band
/// for weight and the top band to tame the hiss.
fn mastering() -> Vec<AudioEffectConfig> {
    let mut eq = AudioEffectConfig::for_kind(AudioEffectKind::Eq).unwrap();
    let AudioEffectConfig::Eq {
        sub_frequency,
        sub_q,
        sub_gain_db,
        ..
    } = &mut eq
    else {
        unreachable!("an EQ")
    };
    (*sub_frequency, *sub_q, *sub_gain_db) = (60.0, 1.0, 9.0);
    let mut dynamics = AudioEffectConfig::for_kind(AudioEffectKind::MultibandDynamics).unwrap();
    let AudioEffectConfig::MultibandDynamics {
        low_crossover_hz,
        high_crossover_hz,
        top_crossover_hz,
        top_band,
        ..
    } = &mut dynamics
    else {
        unreachable!("multiband dynamics")
    };
    (*low_crossover_hz, *high_crossover_hz, *top_crossover_hz) = (250.0, 2_000.0, 9_000.0);
    *top_band = Some(DynamicsBandConfig {
        gain_db: -12.0,
        ..Default::default()
    });
    vec![eq, dynamics]
}

#[test]
fn a_mastering_chain_lifts_the_sub_band_trims_the_top_band_and_leaves_the_mids_alone() {
    // Each tone sits far enough from every other band and crossover that only
    // its own band moves it.
    for (hertz, lifted_db) in [(60.0, 9.0), (1_000.0, 0.0), (19_000.0, -12.0)] {
        let heard = through("Music", mastering(), hertz, 0.25);
        let off_db = db(amplitude_over(&heard, hertz) / f64::from(gain(0.25))) - lifted_db;
        assert!(off_db.abs() < 0.1, "{hertz} Hz: {off_db} dB off");
    }
}

/// An expander on the low band: below -40 dB each dB the hum falls takes two.
fn expander() -> Vec<AudioEffectConfig> {
    let mut dynamics = AudioEffectConfig::for_kind(AudioEffectKind::MultibandDynamics).unwrap();
    let AudioEffectConfig::MultibandDynamics {
        low_crossover_hz,
        high_crossover_hz,
        bands,
        ..
    } = &mut dynamics
    else {
        unreachable!("multiband dynamics")
    };
    (*low_crossover_hz, *high_crossover_hz) = (8_000.0, 16_000.0);
    bands[0] = DynamicsBandConfig {
        lower_threshold_db: -40.0,
        lower_ratio: 0.5,
        attack_ms: 1.0,
        release_ms: 10_000.0,
        ..Default::default()
    };
    vec![dynamics]
}

#[test]
fn an_expander_on_the_ambience_bus_pushes_a_quiet_hum_down_by_its_ratio_and_lets_a_loud_one_by() {
    // The levels are the hum's on the bus, after the pan of its centred voice.
    for (bus_db, heard_db) in [(-30.0, -30.0), (-50.0, -60.0)] {
        let amplitude = 10f64.powf(bus_db / 20.0) as f32 / gain(1.0);
        let heard = through("SFX", expander(), 200.0, amplitude);
        let off_db = db(amplitude_over(&heard, 200.0)) - heard_db;
        assert!(off_db.abs() < 0.5, "a hum at {bus_db} dB: {off_db} dB off");
    }
}

#[test]
fn a_harmonizer_on_the_music_bus_lifts_the_melody_an_octave_and_leaves_none_of_it_dry() {
    let octave_up = AudioEffectConfig::Harmonizer {
        voice_1_semitones: 12.0,
        voice_1_level: 1.0,
        voice_2_semitones: 0.0,
        voice_2_level: 0.0,
        mix: 1.0,
    };
    let heard = through("Music", vec![octave_up], 440.0, 0.5);

    let pitch = rising_crossings(&heard) as f64 * RATE / MEASURED as f64;
    assert!((pitch - 880.0).abs() / 880.0 < 0.01, "{pitch} Hz");
    let full = f64::from(gain(0.5));
    let level_db = db(amplitude_over(&heard, 880.0) / full);
    assert!(level_db.abs() < 0.5, "the octave sits {level_db} dB off");
    let dry = amplitude_over(&heard, 440.0);
    assert!(dry < full * 0.01, "{dry} of the melody is left dry");
}

/// The storm arrives here, and each level is read over two seconds settled
/// either side of it.
const STORM: u64 = 120_000;
const STEADY: usize = 96_000;

/// Steady wind whose speed the game drives through a named input.
fn wind() -> AudioSourceGraph {
    let options = WindOptions {
        turbulence: 0.0,
        ..Default::default()
    };
    let mut graph = AudioSourceGraphDefinition::default();
    graph
        .node(1, SourceGraphNodeKind::Wind { options })
        .node(
            2,
            SourceGraphNodeKind::Input {
                name: "speed".into(),
                signal: AudioGraphSignal::Float,
                default: Some(AudioGraphValue::Float(0.5)),
            },
        )
        .connect(AudioGraphPin::new(2, "out"), AudioGraphPin::new(1, "speed"))
        .output("audio", AudioGraphPin::new(1, "audio"));
    prepare(&graph)
}

fn prepare(graph: &AudioSourceGraphDefinition) -> AudioSourceGraph {
    let options = AudioSourceGraphOptions::default()
        .with_tail_seconds(0.0)
        .with_control_capacity(16);
    graph
        .prepare(&AudioMemory::default(), None, 48_000, options, |_| None)
        .unwrap()
}

#[test]
fn wind_the_game_speeds_up_gets_louder_by_the_authored_amount() {
    let mut h = Harness::new(256);
    let gale = h.audio.play(&wind(), &AudioPlayOptions::default()).unwrap();
    let storm = AudioGraphValue::Float(1.0);
    h.audio.set_graph_value(gale, "speed", storm, STORM).unwrap();
    let heard = left(&play(&mut h, 2 * STORM as usize, 480));

    // Wind sits at 35% of its full level standing still and climbs with speed
    // to the full level, which is the RMS of its band wherever the band sits.
    let at = |speed: f64| f64::from(gain(0.2)) * (0.35 + 0.65 * speed);
    let settled = |from: usize| rms(&heard[from + 12_000..from + 12_000 + STEADY]);
    for (from, speed) in [(0, 0.5), (STORM as usize, 1.0)] {
        let off_db = db(settled(from) / at(speed));
        assert!(off_db.abs() < 0.5, "speed {speed}: {off_db} dB off");
    }
}

/// The strike lands well inside the render, after blocks of silence.
const STRIKE: u64 = 12_000;

/// One mode at 440 Hz that falls 60 dB in a second, struck by a named input.
fn impact() -> AudioSourceGraph {
    let options = ModalOptions {
        modes: vec![ModalMode {
            frequency: 440.0,
            decay: 1.0,
            gain: 0.5,
        }],
        ..Default::default()
    };
    let mut graph = AudioSourceGraphDefinition::default();
    graph
        .node(1, SourceGraphNodeKind::Modal { options })
        .node(
            2,
            SourceGraphNodeKind::Input {
                name: "strike".into(),
                signal: AudioGraphSignal::Trigger,
                default: None,
            },
        )
        .connect(AudioGraphPin::new(2, "out"), AudioGraphPin::new(1, "strike"))
        .output("audio", AudioGraphPin::new(1, "audio"));
    prepare(&graph)
}

#[test]
fn an_impact_the_game_strikes_rings_from_its_sample_at_its_mode_and_decays_as_authored() {
    let mut h = Harness::new(256);
    let bell = h.audio.play(&impact(), &AudioPlayOptions::default()).unwrap();
    h.audio.trigger_graph(bell, "strike", STRIKE).unwrap();
    let heard = left(&play(&mut h, STRIKE as usize + 48_000, 480));

    // A mode starts from zero, so the strike makes no click: the sample after
    // it is the first one heard.
    let first = heard.iter().position(|sample| *sample != 0.0);
    assert_eq!(first, Some(STRIKE as usize + 1), "the strike sounds on its sample");
    let ring = &heard[STRIKE as usize..];
    let peak = ring[..4_800].iter().fold(0.0f32, |peak, s| peak.max(s.abs()));
    let full = gain(0.5);
    assert!((peak - full).abs() < full * 0.01, "{peak} != {full}");
    let pitch = rising_crossings(&ring[..24_000]) as f64 * 2.0;
    assert!((pitch - 440.0).abs() / 440.0 < 0.01, "{pitch} Hz");

    // Windows of 44 whole cycles 0.3 s apart: a 60 dB fall in one second takes
    // 18 dB off over that time.
    let early = rms(&ring[4_800..9_600]);
    let late = rms(&ring[19_200..24_000]);
    let fall_db = db(late / early);
    assert!((fall_db + 18.0).abs() < 0.1, "{fall_db} dB");
}

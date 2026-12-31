use super::*;
use acacia_audio_core::AudioBusId;
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_mixer::event::snapshot::ActiveSnapshot;
use acacia_audio_mixer::event::snapshot::AudioSnapshot;
use acacia_audio_mixer::event::snapshot::blend;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

const FADE_SECONDS: f32 = 1.0;
const FADE_FRAMES: u64 = 48_000;

fn snapshot(name: &str, priority: u8, db: f32) -> AudioSnapshot {
    AudioSnapshot {
        name: name.into(),
        priority,
        bus_volumes: vec![("Master".into(), db)],
        effect_params: Vec::new(),
        fade_in_seconds: FADE_SECONDS,
        fade_out_seconds: FADE_SECONDS,
    }
}

fn activate(h: &mut Harness, data: &AudioSnapshot, fade: AudioFade) {
    h.mixer.register_snapshot(data).unwrap();
    h.mixer.activate_snapshot(&data.name, fade).unwrap();
}

/// Sends the current mix to the engine and returns the master gain at `sample` in dB.
pub(super) fn sampled_db(h: &mut Harness, sample: u64) -> f32 {
    h.mixer.update_snapshots().unwrap();
    h.drain();
    20.0 * h.engine.graph.buses[0].snapshot.gain_at(sample).log10()
}

/// Largest change between neighbouring samples across `samples`, in dB.
pub(super) fn largest_step(h: &mut Harness, samples: impl Iterator<Item = u64>) -> f32 {
    h.mixer.update_snapshots().unwrap();
    h.drain();
    let mix = &h.engine.graph.buses[0].snapshot;
    let mut largest = 0.0_f32;
    let mut previous: Option<f32> = None;
    for sample in samples {
        let db = 20.0 * mix.gain_at(sample).log10();
        if let Some(previous) = previous {
            largest = largest.max((db - previous).abs());
        }
        previous = Some(db);
    }
    largest
}

/// Moves between two activations the way a state change does, over one fade.
fn crossfade(h: &mut Harness, from: &AudioSnapshot, to: &AudioSnapshot) {
    activate(h, from, AudioFade::IMMEDIATE);
    activate(h, to, AudioFade::linear(FADE_SECONDS));
    h.mixer
        .deactivate_snapshot(&from.name, AudioFade::linear(FADE_SECONDS))
        .unwrap();
}

#[test]
fn a_top_layer_starting_over_a_lower_one_has_no_step() {
    let mut h = Harness::new();
    activate(&mut h, &snapshot("low", 1, -12.0), AudioFade::IMMEDIATE);
    activate(&mut h, &snapshot("top", 2, -3.0), AudioFade::linear(FADE_SECONDS));
    // Nine dB over a second is about 0.0002 dB a sample. The old renderer jumped
    // to the top layer's scaled value, about 12 dB, on the first covered sample.
    assert!(largest_step(&mut h, 0..64) < 0.001);
    assert!(largest_step(&mut h, 0..=FADE_FRAMES + 64) < 0.001);
    assert!((sampled_db(&mut h, 0) + 12.0).abs() < 1e-3);
    assert!((sampled_db(&mut h, FADE_FRAMES / 2) + 7.5).abs() < 1e-3);
    assert!((sampled_db(&mut h, FADE_FRAMES) + 3.0).abs() < 1e-3);
}

#[test]
fn a_top_layer_releasing_over_a_lower_one_has_no_step() {
    let mut h = Harness::new();
    activate(&mut h, &snapshot("low", 1, -12.0), AudioFade::IMMEDIATE);
    activate(&mut h, &snapshot("top", 2, -3.0), AudioFade::IMMEDIATE);
    h.mixer
        .deactivate_snapshot("top", AudioFade::linear(FADE_SECONDS))
        .unwrap();
    assert!(largest_step(&mut h, 0..=FADE_FRAMES + 64) < 0.001);
    let around_the_end = FADE_FRAMES - 64..=FADE_FRAMES + 64;
    assert!(largest_step(&mut h, around_the_end) < 0.001);
    assert!((sampled_db(&mut h, 0) + 3.0).abs() < 1e-3);
    assert!((sampled_db(&mut h, FADE_FRAMES) + 12.0).abs() < 1e-3);
}

/// With `remaining *= 1 - weight` this midpoint would read -30 dB.
#[test]
fn a_crossfade_between_equal_values_holds_its_level() {
    let mut h = Harness::new();
    crossfade(&mut h, &snapshot("from", 1, -40.0), &snapshot("to", 1, -40.0));
    for step in 0..=20 {
        let sample = FADE_FRAMES * step / 20;
        let db = sampled_db(&mut h, sample);
        assert!((db + 40.0).abs() < 1e-2, "{db} at sample {sample}");
    }
}

#[test]
fn a_crossfade_between_different_values_is_straight_in_db() {
    for (from, to) in [(1, 1), (1, 2), (2, 1)] {
        let mut h = Harness::new();
        crossfade(&mut h, &snapshot("from", from, -24.0), &snapshot("to", to, -6.0));
        for t in [0.0, 0.1, 0.25, 0.5, 0.75, 0.9, 1.0_f32] {
            let db = sampled_db(&mut h, (t * FADE_FRAMES as f32) as u64);
            let expected = t * -6.0 + (1.0 - t) * -24.0;
            assert!(
                (db - expected).abs() < 1e-2,
                "{db} != {expected} at {t} with priorities {from} and {to}"
            );
        }
    }
}

#[test]
fn rendered_pcm_follows_the_crossfade_and_keeps_an_equal_level() {
    let mut h = Harness::new();
    h.audio
        .play(
            &constant_audio(480_000),
            &AudioPlayOptions {
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
    let dry = h.render(8)[0];
    crossfade(&mut h, &snapshot("from", 1, -20.0), &snapshot("to", 1, -20.0));
    h.mixer.update_snapshots().unwrap();
    for _ in 0..8 {
        let block = h.render(FADE_FRAMES as usize / 8);
        let level = block[block.len() - 2] / dry;
        assert!((level - 0.1).abs() < 1e-3, "{level}");
    }
}

/// Sets the gain of one of two gain effects on the master bus.
fn effect_snapshot(name: &str, priority: u8, slot: u8, value: f32) -> AudioSnapshot {
    AudioSnapshot {
        name: name.into(),
        priority,
        bus_volumes: Vec::new(),
        effect_params: vec![("Master".into(), slot, 0, value)],
        fade_in_seconds: FADE_SECONDS,
        fade_out_seconds: FADE_SECONDS,
    }
}

fn with_gain_effects(h: &mut Harness) {
    let gain = AudioEffectConfig::Gain { gain_db: 0.0 };
    h.mixer.set_effect(AudioBusId(0), 0, Some(&gain)).unwrap();
    h.mixer.set_effect(AudioBusId(0), 1, Some(&gain)).unwrap();
}

/// The value of the first gain effect once the engine has this tick's commands.
fn first_gain(h: &mut Harness) -> f32 {
    h.mixer.update_snapshots().unwrap();
    h.drain();
    h.engine.graph.buses[0].effects.slots[0]
        .as_ref()
        .unwrap()
        .effect()
        .param(0)
        .and_then(|value| acacia_audio_effects::engine::float_value(&value))
        .unwrap()
}

#[test]
fn effect_values_blend_top_down_and_unset_layers_take_nothing() {
    let mut h = Harness::new();
    with_gain_effects(&mut h);
    activate(&mut h, &effect_snapshot("low", 1, 0, -12.0), AudioFade::IMMEDIATE);
    activate(
        &mut h,
        &effect_snapshot("top", 2, 0, -3.0),
        AudioFade::linear(FADE_SECONDS),
    );
    // Sets another effect, so at full weight it must not hide the two below.
    activate(&mut h, &effect_snapshot("other", 3, 1, -6.0), AudioFade::IMMEDIATE);
    h.render(FADE_FRAMES as usize / 4);
    let value = first_gain(&mut h);
    assert!((value + 9.75).abs() < 1e-3, "{value}");
}

#[test]
fn a_partial_effect_layer_alone_still_blends_against_the_base() {
    let mut h = Harness::new();
    with_gain_effects(&mut h);
    activate(
        &mut h,
        &effect_snapshot("only", 1, 0, -12.0),
        AudioFade::linear(FADE_SECONDS),
    );
    h.render(FADE_FRAMES as usize / 2);
    let value = first_gain(&mut h);
    assert!((value + 6.0).abs() < 1e-3, "{value}");
}

/// Two partial snapshots that leave part of the base uncovered: the top at a
/// quarter, the one below at half, both setting the volume and the first gain.
#[test]
fn the_blend_helper_mixes_partly_overlapping_snapshots_as_the_mixer_does() {
    let mut h = Harness::new();
    with_gain_effects(&mut h);
    let mut low = snapshot("low", 1, -12.0);
    low.effect_params.push(("Master".into(), 0, 0, -12.0));
    let mut top = snapshot("top", 2, -3.0);
    top.effect_params.push(("Master".into(), 0, 0, -3.0));
    activate(&mut h, &low, AudioFade::linear(FADE_SECONDS / 2.0));
    activate(&mut h, &top, AudioFade::linear(FADE_SECONDS));
    let quarter = FADE_FRAMES / 4;
    h.render(quarter as usize);
    let heard_db = sampled_db(&mut h, quarter);
    let heard_gain = first_gain(&mut h);

    let mix = blend(
        &[
            ActiveSnapshot {
                name: "low".into(),
                weight: 0.5,
                activated_at: 0,
            },
            ActiveSnapshot {
                name: "top".into(),
                weight: 0.25,
                activated_at: 1,
            },
        ],
        &[low, top],
    );
    // A quarter of -3 dB over half of -12 dB, the last quarter at the base.
    assert!((heard_db + 6.75).abs() < 1e-3, "{heard_db}");
    assert!((mix.bus_volumes[0].volume_db - heard_db).abs() < 1e-3);
    let effect = &mix.effect_params[0];
    assert!((effect.weight - 0.75).abs() < 1e-6, "{effect:?}");
    let base = 0.0;
    let blended = base + (effect.value - base) * effect.weight;
    assert!((blended - heard_gain).abs() < 1e-3, "{blended} {heard_gain}");
    assert!((heard_gain + 6.75).abs() < 1e-3, "{heard_gain}");
}

#[test]
fn blending_overlapping_layers_costs_the_callback_no_allocation() {
    let mut h = Harness::new();
    h.audio
        .play(
            &constant_audio(480_000),
            &AudioPlayOptions {
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
    h.render(256);
    let mut output = [0.0; 512];
    let idle = measure_memory_operations(|| {
        h.engine.render(&mut output, 256, 2, 48_000);
    });

    crossfade(&mut h, &snapshot("from", 1, -24.0), &snapshot("to", 2, -6.0));
    h.mixer.update_snapshots().unwrap();
    h.drain();
    let blended = measure_memory_operations(|| {
        h.engine.render(&mut output, 256, 2, 48_000);
    });
    assert_eq!(blended.allocations, idle.allocations);
    assert_eq!(blended.deallocations, idle.deallocations);
    assert_eq!(blended.allocations, 0);
    assert_eq!(blended.deallocations, 0);
}

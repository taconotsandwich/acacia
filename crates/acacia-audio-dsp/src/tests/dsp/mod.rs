use super::*;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

mod additional;
mod band_growth;
mod snapshots;
mod wide;

const SAMPLE_RATE: u32 = 48_000;
const CHANNELS: usize = 2;
const FRAMES: usize = 512;
const CONFIG_TAGS: &[&str] = &[
    "LowPass",
    "HighPass",
    "BandPass",
    "Notch",
    "LowShelf",
    "HighShelf",
    "Peaking",
    "Gain",
    "Pan",
    "Delay",
    "Compressor",
    "Limiter",
    "Gate",
    "Reverb",
    "Chorus",
    "Flanger",
    "Phaser",
    "Tremolo",
    "Distortion",
    "Bitcrusher",
    "Eq",
    "PitchShift",
    "Normalize",
    "MultibandDynamics",
    "Harmonizer",
];

fn default_effects() -> Vec<Box<dyn DspEffect>> {
    CONFIG_TAGS
        .iter()
        .map(|tag| {
            let source = format!("type = \"{tag}\"");
            let config: DspEffectConfig = toml::from_str(&source).unwrap();
            config
                .build(
                    FRAMES,
                    CHANNELS,
                    SAMPLE_RATE,
                    &acacia_audio_core::AudioMemory::default(),
                )
                .unwrap()
        })
        .collect()
}

fn assert_indices(effect: &dyn DspEffect, indices: &[usize]) {
    assert_eq!(indices.len(), effect.params().len(), "{}", effect.name());
    for (expected, index) in indices.iter().copied().enumerate() {
        assert_eq!(index, expected, "{} parameter {expected}", effect.name());
    }
}

#[test]
fn associated_indices_cover_each_parameter_table_in_order() {
    assert_indices(&LowPass::new(SAMPLE_RATE), &[LowPass::CUTOFF, LowPass::Q]);
    assert_indices(
        &HighPass::new(SAMPLE_RATE),
        &[HighPass::CUTOFF, HighPass::Q],
    );
    assert_indices(
        &BandPass::new(SAMPLE_RATE),
        &[BandPass::CUTOFF, BandPass::Q],
    );
    assert_indices(&Notch::new(SAMPLE_RATE), &[Notch::CUTOFF, Notch::Q]);
    assert_indices(
        &LowShelf::new(SAMPLE_RATE),
        &[LowShelf::CUTOFF, LowShelf::GAIN_DB],
    );
    assert_indices(
        &HighShelf::new(SAMPLE_RATE),
        &[HighShelf::CUTOFF, HighShelf::GAIN_DB],
    );
    assert_indices(
        &Peaking::new(SAMPLE_RATE),
        &[Peaking::CUTOFF, Peaking::Q, Peaking::GAIN_DB],
    );
    assert_indices(&Gain::new(), &[Gain::GAIN_DB]);
    assert_indices(&Pan::new(), &[Pan::PAN]);
    assert_indices(
        &Delay::new(
            CHANNELS,
            SAMPLE_RATE,
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap(),
        &[Delay::TIME_MS, Delay::FEEDBACK, Delay::MIX],
    );
    assert_indices(
        &Compressor::new(SAMPLE_RATE),
        &[
            Compressor::THRESHOLD_DB,
            Compressor::RATIO,
            Compressor::ATTACK_MS,
            Compressor::RELEASE_MS,
            Compressor::MAKEUP_DB,
        ],
    );
    assert_indices(
        &Limiter::new(
            CHANNELS,
            SAMPLE_RATE,
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap(),
        &[
            Limiter::CEILING_DB,
            Limiter::LOOKAHEAD_MS,
            Limiter::RELEASE_MS,
        ],
    );
    assert_indices(
        &Gate::new(SAMPLE_RATE),
        &[
            Gate::THRESHOLD_DB,
            Gate::ATTACK_MS,
            Gate::RELEASE_MS,
            Gate::HOLD_MS,
        ],
    );
    assert_indices(
        &Reverb::new(
            CHANNELS,
            SAMPLE_RATE,
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap(),
        &[
            Reverb::ROOM_SIZE,
            Reverb::DAMPING,
            Reverb::PRE_DELAY_MS,
            Reverb::MIX,
            Reverb::DECAY_SECONDS,
        ],
    );
    assert_indices(
        &Normalize::new(SAMPLE_RATE),
        &[
            Normalize::FADE_MS,
            Normalize::THRESHOLD,
            Normalize::MAX_GAIN,
        ],
    );
    #[cfg(feature = "convolution")]
    assert_indices(
        &ConvolutionReverb::new(FRAMES, CHANNELS, &acacia_audio_core::AudioMemory::default())
            .unwrap(),
        &[ConvolutionReverb::MIX, ConvolutionReverb::GAIN_DB],
    );
}

#[test]
fn parameter_tables_have_valid_defaults_and_runtime_clamping() {
    for mut effect in default_effects() {
        for param in effect.params() {
            assert!(
                param.float_bounds().unwrap().0 <= param.float_bounds().unwrap().2,
                "{}: {}",
                effect.name(),
                param.name
            );
            assert!(
                param.float_bounds().unwrap().2 <= param.float_bounds().unwrap().1,
                "{}: {}",
                effect.name(),
                param.name
            );
        }

        let parameters = effect.params().to_vec();
        for (index, param) in parameters.iter().enumerate() {
            assert!(effect.set_param(index, (f32::INFINITY).into()));
            assert_eq!(
                effect.param(index).and_then(|value| value.float()),
                Some(param.float_bounds().unwrap().1)
            );
            assert!(effect.set_param(index, (f32::NEG_INFINITY).into()));
            assert_eq!(
                effect.param(index).and_then(|value| value.float()),
                Some(param.float_bounds().unwrap().0)
            );
            assert!(effect.set_param(index, (f32::NAN).into()));
            assert_eq!(
                effect.param(index).and_then(|value| value.float()),
                Some(param.float_bounds().unwrap().2)
            );
        }

        let unknown = effect.params().len();
        let prior = effect.param(0).and_then(|value| value.float());
        assert!(!effect.set_param(unknown, (1.0).into()));
        assert_eq!(effect.param(unknown).and_then(|value| value.float()), None);
        assert_eq!(effect.param(0).and_then(|value| value.float()), prior);
    }
}

#[test]
fn every_effect_flushes_non_finite_samples() {
    for mut effect in default_effects() {
        let mut buffer = [0.25; FRAMES * CHANNELS];
        buffer[0] = f32::NAN;
        buffer[1] = f32::INFINITY;
        buffer[2] = f32::NEG_INFINITY;
        effect.process(&mut buffer, FRAMES, CHANNELS, SAMPLE_RATE, None);
        assert!(
            buffer.iter().all(|sample| sample.is_finite()),
            "{} left a non-finite output",
            effect.name()
        );
    }
}

#[test]
fn every_effect_processes_without_allocating() {
    for mut effect in default_effects() {
        let mut buffer = [0.25; FRAMES * CHANNELS];
        effect.reset();
        let operations = measure_memory_operations(|| {
            effect.process(&mut buffer, FRAMES, CHANNELS, SAMPLE_RATE, None);
        });
        assert_eq!(operations.allocations, 0, "{} allocated", effect.name());
        assert_eq!(operations.deallocations, 0, "{} deallocated", effect.name());
    }
}

#[test]
fn effect_kind_names_are_stable() {
    for effect in default_effects() {
        assert_eq!(effect.name(), effect.kind().name());
    }
}

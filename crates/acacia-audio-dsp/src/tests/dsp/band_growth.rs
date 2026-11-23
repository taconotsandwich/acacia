//! Eq and MultibandDynamics grew bands after configurations and checkpoints
//! existed. The pinned references were rendered by the effects as they were
//! before the growth, and stay as they are.
use super::*;
use crate::dsp::DspSidechain;
use crate::dsp::multiband::DynamicsBandConfig;
use crate::dsp::sidechain::DspSidechainInternal;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

const FRAMES: usize = 2048;
const CHECKPOINT: usize = 1024;
const MAX_FRAMES: usize = 64;
const BLOCKS: [usize; 4] = [64, 7, 33, 19];
const RATE: u32 = 48_000;

mod response;

const EQ: &str = r#"
type = "Eq"
low_gain_db = 6.0
low_mid_frequency = 640.0
low_mid_q = 1.4
low_mid_gain_db = -4.5
high_mid_gain_db = 3.0
high_frequency = 9000.0
high_gain_db = -9.0
"#;

const MULTIBAND: &str = r#"
type = "MultibandDynamics"
low_crossover_hz = 180.0
high_crossover_hz = 2800.0
lookahead_ms = 2.0

[[bands]]
upper_threshold_db = -24.0
upper_ratio = 4.0
attack_ms = 2.0
release_ms = 40.0
gain_db = 1.5

[[bands]]
lower_threshold_db = -40.0
lower_ratio = 0.5
attack_ms = 1.0
release_ms = 30.0

[[bands]]
upper_threshold_db = -30.0
upper_ratio = 2.0
lower_threshold_db = -50.0
lower_ratio = 2.0
gain_db = -3.0
"#;

const KEYED: &str = r#"
type = "MultibandDynamics"
low_crossover_hz = 300.0
high_crossover_hz = 2000.0
lookahead_ms = 1.0
sidechain = 7

[[bands]]
upper_threshold_db = -30.0
upper_ratio = 8.0
attack_ms = 1.0
release_ms = 20.0

[[bands]]
upper_threshold_db = -30.0
upper_ratio = 8.0
attack_ms = 1.0
release_ms = 20.0

[[bands]]
lower_threshold_db = -36.0
lower_ratio = 0.5
attack_ms = 1.0
release_ms = 20.0
"#;

struct Pin {
    name: &'static str,
    document: &'static str,
    rate: u32,
    keyed: bool,
    pcm: &'static [u8],
    snapshot: &'static [u8],
}

const PINS: [Pin; 3] = [
    Pin {
        name: "eq",
        document: EQ,
        rate: 48_000,
        keyed: false,
        pcm: include_bytes!("band_growth/eq.pcm"),
        snapshot: include_bytes!("band_growth/eq.snapshot"),
    },
    Pin {
        name: "multiband",
        document: MULTIBAND,
        rate: 48_000,
        keyed: false,
        pcm: include_bytes!("band_growth/multiband.pcm"),
        snapshot: include_bytes!("band_growth/multiband.snapshot"),
    },
    Pin {
        name: "keyed",
        document: KEYED,
        rate: 16_000,
        keyed: true,
        pcm: include_bytes!("band_growth/keyed.pcm"),
        snapshot: include_bytes!("band_growth/keyed.snapshot"),
    },
];

/// Noise from a shift register, stepped through levels so that every band
/// crosses its thresholds. No libm, so the input cannot differ by platform.
fn noise(seed: u32, frames: usize) -> Vec<f32> {
    const LEVELS: [f32; 6] = [0.9, 0.2, 0.02, 0.002, 0.5, 0.05];
    let mut register = seed;
    (0..frames * 2)
        .map(|index| {
            register ^= register << 13;
            register ^= register >> 17;
            register ^= register << 5;
            let value = (register >> 8) as f32 / (1u32 << 23) as f32 - 1.0;
            value * LEVELS[index / 2 / 128 % LEVELS.len()]
        })
        .collect()
}

fn build(document: &str, rate: u32) -> Box<dyn DspEffect> {
    toml::from_str::<DspEffectConfig>(document)
        .unwrap()
        .build(
            MAX_FRAMES,
            2,
            rate,
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap()
}

fn render(
    effect: &mut dyn DspEffect,
    samples: &mut [f32],
    key: Option<&[f32]>,
    frames: std::ops::Range<usize>,
    rate: u32,
) {
    let mut start = frames.start;
    for count in BLOCKS.into_iter().cycle() {
        if start == frames.end {
            break;
        }
        let count = count.min(frames.end - start);
        let input = key
            .map(|key| DspSidechain::history(key, 2, 0..FRAMES as u64, start as u64, MAX_FRAMES));
        effect.process(
            &mut samples[start * 2..(start + count) * 2],
            count,
            2,
            rate,
            input,
        );
        start += count;
    }
}

/// The pins came from the Linux image's libm. Rendering is exact there, and
/// elsewhere `powf`, `tan`, and `sin_cos` may round the coefficients differently.
fn assert_pinned(name: &str, actual: &[f32], pin: &[u8]) {
    let expected: Vec<f32> = pin
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&bytes| f32::from_le_bytes(bytes))
        .collect();
    assert_eq!(actual.len(), expected.len(), "{name}");
    let exact = cfg!(all(target_os = "linux", target_arch = "x86_64"));
    for (index, (actual, expected)) in actual.iter().zip(&expected).enumerate() {
        if exact {
            assert_eq!(
                actual.to_bits(),
                expected.to_bits(),
                "{name} sample {index}: {actual} against {expected}"
            );
        } else {
            assert!((actual - expected).abs() <= 1e-4, "{name} sample {index}");
        }
    }
}

fn snapshot_bytes(effect: &dyn DspEffect) -> Vec<u8> {
    let mut bytes = vec![0; effect.snapshot_size().unwrap()];
    effect.write_snapshot(&mut bytes.as_mut_slice()).unwrap();
    bytes
}

#[test]
fn old_documents_render_their_pinned_pcm() {
    let key = noise(0x51ED_270B, FRAMES);
    for pin in &PINS {
        let key = pin.keyed.then_some(key.as_slice());
        let mut effect = build(pin.document, pin.rate);
        let mut samples = noise(0xACE1_2B47, FRAMES);
        render(effect.as_mut(), &mut samples, key, 0..CHECKPOINT, pin.rate);
        render(
            effect.as_mut(),
            &mut samples,
            key,
            CHECKPOINT..FRAMES,
            pin.rate,
        );
        assert_pinned(pin.name, &samples, pin.pcm);
    }
}

#[test]
fn old_documents_still_write_their_pinned_snapshots() {
    let key = noise(0x51ED_270B, FRAMES);
    for pin in &PINS {
        let key = pin.keyed.then_some(key.as_slice());
        let mut effect = build(pin.document, pin.rate);
        let mut samples = noise(0xACE1_2B47, FRAMES);
        render(effect.as_mut(), &mut samples, key, 0..CHECKPOINT, pin.rate);
        let bytes = snapshot_bytes(effect.as_ref());
        assert_eq!(bytes.len(), pin.snapshot.len(), "{}", pin.name);
        if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            assert!(bytes == pin.snapshot, "{}", pin.name);
        }
    }
}

#[test]
fn old_snapshots_restore_and_resume_their_pinned_pcm() {
    let key = noise(0x51ED_270B, FRAMES);
    for pin in &PINS {
        let key = pin.keyed.then_some(key.as_slice());
        let mut effect = build(pin.document, pin.rate);
        effect.restore_snapshot(pin.snapshot).unwrap();
        assert!(
            snapshot_bytes(effect.as_ref()) == pin.snapshot,
            "{}",
            pin.name
        );
        let mut samples = noise(0xACE1_2B47, FRAMES);
        render(
            effect.as_mut(),
            &mut samples,
            key,
            CHECKPOINT..FRAMES,
            pin.rate,
        );
        assert_pinned(
            pin.name,
            &samples[CHECKPOINT * 2..],
            &pin.pcm[CHECKPOINT * 2 * 4..],
        );
    }
}

#[test]
fn old_snapshots_put_a_used_new_band_back_at_rest() {
    let mut eq = build(EQ, RATE);
    eq.set_param(Eq::AIR_GAIN_DB, (6.0).into());
    eq.restore_snapshot(PINS[0].snapshot).unwrap();
    assert_eq!(eq.param(Eq::AIR_GAIN_DB).unwrap().float(), Some(0.0));
    let mut multiband = build(MULTIBAND, RATE);
    multiband.set_param(MultibandDynamics::TOP_MIX, (1.0).into());
    multiband.restore_snapshot(PINS[1].snapshot).unwrap();
    assert_eq!(
        multiband.param(MultibandDynamics::TOP_MIX).unwrap().float(),
        Some(0.0)
    );
    let mut samples = noise(0xACE1_2B47, FRAMES);
    render(
        multiband.as_mut(),
        &mut samples,
        None,
        CHECKPOINT..FRAMES,
        RATE,
    );
    assert_pinned(
        "multiband",
        &samples[CHECKPOINT * 2..],
        &PINS[1].pcm[CHECKPOINT * 2 * 4..],
    );
}

#[test]
fn old_documents_serialize_without_the_new_fields() {
    for pin in &PINS {
        let config: DspEffectConfig = toml::from_str(pin.document).unwrap();
        let text = serde_json::to_string(&config).unwrap();
        for new in ["sub_", "air_", "top_"] {
            assert!(!text.contains(new), "{}: {text}", pin.name);
        }
        assert_eq!(
            serde_json::from_str::<DspEffectConfig>(&text).unwrap(),
            config
        );
    }
}

fn eq_with_new_bands() -> Box<dyn DspEffect> {
    let config = DspEffectConfig::Eq {
        low_frequency: 100.0,
        low_q: 0.7,
        low_gain_db: 2.0,
        low_mid_frequency: 500.0,
        low_mid_q: 0.7,
        low_mid_gain_db: 0.0,
        high_mid_frequency: 2500.0,
        high_mid_q: 0.7,
        high_mid_gain_db: 0.0,
        high_frequency: 10000.0,
        high_q: 0.7,
        high_gain_db: 0.0,
        sub_frequency: 45.0,
        sub_q: 1.0,
        sub_gain_db: 4.0,
        air_frequency: 15000.0,
        air_q: 0.7,
        air_gain_db: -3.0,
    };
    config
        .build(
            MAX_FRAMES,
            2,
            RATE,
            &acacia_audio_core::AudioMemory::default(),
        )
        .unwrap()
}

fn multiband_with_top() -> Box<dyn DspEffect> {
    let DspEffectConfig::MultibandDynamics {
        low_crossover_hz,
        high_crossover_hz,
        bands,
        lookahead_ms,
        sidechain,
        ..
    } = toml::from_str(MULTIBAND).unwrap()
    else {
        unreachable!();
    };
    DspEffectConfig::MultibandDynamics {
        low_crossover_hz,
        high_crossover_hz,
        bands,
        lookahead_ms,
        sidechain,
        top_crossover_hz: 7000.0,
        top_band: Some(DynamicsBandConfig {
            upper_threshold_db: -30.0,
            upper_ratio: 3.0,
            attack_ms: 1.0,
            release_ms: 25.0,
            ..DynamicsBandConfig::default()
        }),
    }
    .build(
        MAX_FRAMES,
        2,
        RATE,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap()
}

#[test]
fn snapshots_with_new_bands_resume_exactly_and_reject_damage_atomically() {
    for (name, make) in [
        ("eq", eq_with_new_bands as fn() -> Box<dyn DspEffect>),
        ("multiband", multiband_with_top),
    ] {
        let mut original = make();
        let mut samples = noise(0x1234_5678, FRAMES);
        render(original.as_mut(), &mut samples, None, 0..CHECKPOINT, RATE);
        let saved = snapshot_bytes(original.as_ref());
        let mut resumed = make();
        resumed.reset();
        resumed.restore_snapshot(&saved).unwrap();
        assert!(snapshot_bytes(resumed.as_ref()) == saved, "{name}");
        let mut other = samples.clone();
        render(
            original.as_mut(),
            &mut samples,
            None,
            CHECKPOINT..FRAMES,
            RATE,
        );
        render(resumed.as_mut(), &mut other, None, CHECKPOINT..FRAMES, RATE);
        assert!(
            samples
                .iter()
                .zip(&other)
                .all(|(a, b)| a.to_bits() == b.to_bits()),
            "{name} diverged after restoring"
        );

        let before = snapshot_bytes(resumed.as_ref());
        assert!(resumed.restore_snapshot(&saved[..saved.len() - 1]).is_err());
        let mut extended = saved.clone();
        extended.push(0);
        assert!(resumed.restore_snapshot(&extended).is_err());
        assert!(snapshot_bytes(resumed.as_ref()) == before, "{name}");
    }
}

#[test]
fn a_snapshot_taken_during_a_ramp_and_drain_resumes_exactly() {
    let mut original = multiband_with_top();
    let mut samples = noise(0x0BAD_F00D, FRAMES);
    render(original.as_mut(), &mut samples, None, 0..256, RATE);
    original.set_param(MultibandDynamics::TOP_MIX, (0.0).into());
    render(original.as_mut(), &mut samples, None, 256..400, RATE);
    let saved = snapshot_bytes(original.as_ref());
    let mut resumed = multiband_with_top();
    resumed.restore_snapshot(&saved).unwrap();
    let mut other = samples.clone();
    render(original.as_mut(), &mut samples, None, 400..FRAMES, RATE);
    render(resumed.as_mut(), &mut other, None, 400..FRAMES, RATE);
    assert!(
        samples
            .iter()
            .zip(&other)
            .all(|(a, b)| a.to_bits() == b.to_bits())
    );
}

#[test]
fn new_bands_run_and_toggle_without_allocating() {
    let key = noise(0x51ED_270B, FRAMES);
    let mut keyed = build(KEYED, RATE);
    let mut top = multiband_with_top();
    let mut eq = eq_with_new_bands();
    let mut input = noise(0xACE1_2B47, FRAMES);
    let operations = measure_memory_operations(|| {
        render(top.as_mut(), &mut input, None, 0..512, RATE);
        top.set_param(MultibandDynamics::TOP_MIX, (0.0).into());
        render(top.as_mut(), &mut input, None, 512..1536, RATE);
        top.set_param(MultibandDynamics::TOP_MIX, (1.0).into());
        render(top.as_mut(), &mut input, None, 1536..FRAMES, RATE);
        keyed.set_param(MultibandDynamics::TOP_MIX, (1.0).into());
        render(
            keyed.as_mut(),
            &mut input,
            Some(key.as_slice()),
            0..FRAMES,
            RATE,
        );
        eq.set_param(Eq::AIR_GAIN_DB, (0.0).into());
        render(eq.as_mut(), &mut input, None, 0..FRAMES, RATE);
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
}

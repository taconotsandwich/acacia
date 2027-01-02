use super::*;
use acacia_audio_core::engine::RawId as _;

fn sources() -> [AudioModulator; 4] {
    [
        AudioModulator::Lfo {
            waveform: AudioLfoWaveform::Sine,
            frequency_hz: 13.71,
            phase: 0.314,
            min: 0.1,
            max: 0.8,
            target: AudioModulationTarget::Volume,
            combination: AudioModulationCombination::Multiply,
        },
        AudioModulator::Random {
            min: 0.2,
            max: 0.9,
            rate_hz: 73.13,
            seed: 917,
            target: AudioModulationTarget::Volume,
            combination: AudioModulationCombination::Multiply,
        },
        AudioModulator::Ahdsr {
            attack_seconds: 0.02,
            hold_seconds: 0.03,
            decay_seconds: 0.04,
            sustain: 0.6,
            release_seconds: 0.5,
            target: AudioModulationTarget::Volume,
            combination: AudioModulationCombination::Multiply,
        },
        AudioModulator::Sidechain {
            key_bus: acacia_audio_core::AudioBusId::from_raw(9),
            attack_seconds: 0.013,
            release_seconds: 0.137,
            floor_db: -40.0,
            ceiling_db: 0.0,
            min: 0.1,
            max: 0.9,
            inverted: true,
            target: AudioModulationTarget::Volume,
            combination: AudioModulationCombination::Multiply,
        },
    ]
}

#[test]
fn modulator_snapshot_preserves_phase_random_release_and_sidechain_continuation() {
    for source in sources() {
        for frames in [0, 1, 37, 1200] {
            let mut original = ModulatorState::new(source);
            for frame in 0..frames {
                original.next(1000, (frame as f32 * 0.013).sin().abs());
                if frame == 31 {
                    original.key_off();
                }
            }
            let bytes = serde_json::to_vec(&original.snapshot()).unwrap();
            let recorded: RecordedModulator = serde_json::from_slice(&bytes).unwrap();
            let mut restored = recorded.prepare().unwrap();
            for frame in 0..1500 {
                let input = (frame as f32 * 0.031).sin().abs();
                let rate = if frame < 511 { 1000 } else { 44100 };
                assert_eq!(
                    original.next(rate, input).to_bits(),
                    restored.next(rate, input).to_bits(),
                    "{source:?}, history {frames}, sample {frame}"
                );
                if frame == 712 {
                    original.key_off();
                    restored.key_off();
                }
            }
        }
    }
}

#[test]
fn modulator_snapshot_rejects_invalid_phase_release_and_envelope_state() {
    let original = ModulatorState::new(sources()[0]).snapshot();
    for fault in 0..9 {
        let mut recorded = original;
        match fault {
            0 => recorded.seconds_bits = f64::NAN.to_bits(),
            1 => recorded.phase_bits = 1_f64.to_bits(),
            2 => recorded.random_value = 1.0,
            3 => recorded.release = Some((0, 0.5)),
            4 => recorded.sidechain_level = -0.1,
            5 => recorded.attack_coefficient = f32::INFINITY,
            6 => recorded.release_coefficient = -0.1,
            7 => {
                recorded.definition = sources()[2];
                recorded.release = Some((1_f64.to_bits(), 0.5));
            }
            8 => {
                recorded.definition = sources()[2];
                recorded.release = Some((0, f32::NAN));
            }
            _ => unreachable!(),
        }
        assert!(recorded.prepare().is_err(), "fault {fault}");
    }
}

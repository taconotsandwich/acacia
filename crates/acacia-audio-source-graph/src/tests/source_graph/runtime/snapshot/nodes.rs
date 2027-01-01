use super::*;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::{AudioClip, AudioMemory};
use acacia_audio_voice::voice::granular::{AudioGranularOptions, Granulator};
use acacia_audio_voice::voice::oscillator::{AudioOscillatorOptions, Oscillator};

fn written(write: impl FnOnce(&mut Vec<u8>) -> Result<usize, AudioProcessorSnapshotError>) -> Vec<u8> {
    let mut bytes = Vec::new();
    assert_eq!(write(&mut bytes).unwrap(), bytes.len());
    bytes
}

#[test]
fn an_oscillator_restores_a_finite_nonnegative_frequency_only() {
    let options = AudioOscillatorOptions::default();
    for (frequency, accepted) in [(0.0, true), (220.0, true), (-1.0, false), (f64::NAN, false)] {
        // The history carries the options it was written under.
        let saved_options = AudioOscillatorOptions { frequency, ..options };
        let history = written(|bytes| Oscillator::new(saved_options).write_snapshot(bytes));
        let mut node = NodeState::Oscillator {
            source: Oscillator::new(options),
            options,
        };
        let saved: SavedNode = SavedNode::Oscillator {
            options: saved_options,
            history: history.len(),
        };
        let restored = saved.restore(&mut node, &mut history.as_slice());
        assert_eq!(restored.is_ok(), accepted, "{frequency}");
    }
}

#[test]
fn a_granular_node_restores_only_its_live_options() {
    let memory = AudioMemory::default();
    let clip = AudioClip::buffered(std::sync::Arc::from(vec![0.25; 4_800]), 48_000, 1, 4_800, 0.1);
    let options = AudioGranularOptions::default();
    // The history carries the options it was written under; options that
    // cannot build a granulator get the node's own history.
    let restore = |saved: AudioGranularOptions| {
        let history = written(|bytes| {
            Granulator::new(&clip, saved, &memory)
                .or_else(|_| Granulator::new(&clip, options, &memory))
                .unwrap()
                .write_snapshot(bytes)
        });
        let mut node = NodeState::Granular {
            source: Granulator::new(&clip, options, &memory).unwrap(),
            playing: false,
        };
        let saved: SavedNode = SavedNode::Granular {
            options: saved,
            playing: true,
            history: history.len(),
        };
        let restored = saved.restore(&mut node, &mut history.as_slice());
        (
            restored.is_ok(),
            matches!(node, NodeState::Granular { playing: true, .. }),
        )
    };
    let live = AudioGranularOptions {
        grain_pitch: 2.0,
        grains_per_second: 40.0,
        ..options
    };
    assert_eq!(restore(live), (true, true));
    // A grain length the node was not built with, though valid in itself.
    let longer = AudioGranularOptions {
        grain_seconds: 0.2,
        ..options
    };
    assert!(longer.validate().is_ok());
    assert_eq!(restore(longer), (false, false));
    let out_of_range = AudioGranularOptions {
        grain_pitch: 8.0,
        ..options
    };
    assert_eq!(restore(out_of_range), (false, false));
}

#[test]
fn an_interval_restores_a_phase_within_its_period() {
    let mut node = NodeState::Interval {
        period: 1.0,
        phase: 0.0,
    };
    for phase in [0.0, 0.5, 1.0] {
        let saved: SavedNode = SavedNode::Interval(phase);
        saved.restore(&mut node, &mut &[][..]).unwrap();
        assert!(matches!(node, NodeState::Interval { phase: restored, .. } if restored == phase));
    }
    for phase in [-0.1, 1.5, f64::NAN] {
        let saved: SavedNode = SavedNode::Interval(phase);
        assert!(saved.restore(&mut node, &mut &[][..]).is_err(), "{phase}");
    }
}

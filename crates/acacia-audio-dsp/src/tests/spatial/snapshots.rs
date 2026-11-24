use super::*;
use acacia_audio_effects::DspSnapshotError;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

pub(super) fn save(processor: &dyn HrtfSpatializer) -> Vec<u8> {
    let mut bytes = vec![0; processor.snapshot_size().unwrap()];
    let memory = measure_memory_operations(|| {
        assert_eq!(processor.snapshot_size().unwrap(), bytes.len());
        assert_eq!(
            processor.write_snapshot(&mut bytes.as_mut_slice()).unwrap(),
            bytes.len()
        );
    });
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    bytes
}

#[test]
fn panning_snapshot_preserves_gains_and_rejects_incomplete_writes_without_allocating() {
    let mut original = PanningSpatializer::default();
    for azimuth in [-2.0, -0.71, 0.0, 0.83, 2.1] {
        original.set_direction(azimuth, 0.1);
        let bytes = save(&original);
        let mut restored = PanningSpatializer::default();
        restored.restore_snapshot(&bytes).unwrap();
        for input in [[0.13, -0.79], [1.0, 1.0], [-0.7, 0.19]] {
            assert_eq!(original.process(input), restored.process(input));
        }
        for length in [0, 1, bytes.len() - 1] {
            let mut short = vec![0; length];
            let memory = measure_memory_operations(|| {
                assert_eq!(
                    original.write_snapshot(&mut short.as_mut_slice()),
                    Err(DspSnapshotError::WriteFailed)
                );
            });
            assert_eq!((memory.allocations, memory.deallocations), (0, 0));
        }
        for invalid in [&bytes[..bytes.len() - 1], &[0; 13][..]] {
            assert_eq!(
                restored.restore_snapshot(invalid),
                Err(DspSnapshotError::InvalidState)
            );
            assert_eq!(save(&restored), bytes);
        }
    }
}

#[cfg(feature = "hrtf")]
#[test]
fn measured_snapshot_keeps_convolution_and_direction_crossfades_at_every_output_rate() {
    for rate in [8000, 44100, 48000, 96000, 192000] {
        let dataset = HrtfDataset::kemar(rate, &acacia_audio_core::AudioMemory::default()).unwrap();
        for history in [0, 1, 37, 293] {
            let mut original = MeasuredHrtf::new(std::sync::Arc::clone(&dataset)).unwrap();
            if history > 0 {
                original.set_direction(-0.73, 0.13);
            }
            for frame in 0..history {
                original.process([(frame as f32 * 0.071).sin(), (frame as f32 * 0.091).cos()]);
            }
            if history > 17 {
                original.set_direction(1.13, -0.31);
                for _ in 0..3 {
                    original.process([0.31, -0.19]);
                }
            }
            let bytes = save(original.as_ref());
            assert!(
                bytes.len() < 16000,
                "KEMAR snapshot must omit immutable responses"
            );
            let mut restored = MeasuredHrtf::new(std::sync::Arc::clone(&dataset)).unwrap();
            restored.restore_snapshot(&bytes).unwrap();
            for frame in 0..500 {
                if frame == 53 {
                    original.set_direction(2.17, 0.29);
                    restored.set_direction(2.17, 0.29);
                }
                let input = [
                    (frame as f32 * 0.17).sin() * 0.13,
                    (frame as f32 * 0.37).cos() * 0.19,
                ];
                assert_eq!(
                    original.process(input),
                    restored.process(input),
                    "rate {rate}, history {history}, frame {frame}"
                );
            }
            original.reset();
            let mut reset = MeasuredHrtf::new(std::sync::Arc::clone(&dataset)).unwrap();
            reset.restore_snapshot(&save(original.as_ref())).unwrap();
            for _ in 0..5 {
                assert_eq!(original.process([0.2; 2]), reset.process([0.2; 2]));
            }
            original.set_direction(0.19, 0.71);
            reset.set_direction(0.19, 0.71);
            for _ in 0..300 {
                assert_eq!(original.process([0.0; 2]), reset.process([0.0; 2]));
            }
        }
    }
}

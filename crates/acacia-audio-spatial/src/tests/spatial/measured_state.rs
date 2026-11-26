use super::*;
use crate::spatial::hrtf::{
    HrtfMeasurement, PanningSpatializer, Spatializer, snapshot, snapshot_tests::save,
};

fn dataset(gain: f32) -> Arc<HrtfDataset> {
    HrtfDataset::new(
        48000,
        &[HrtfMeasurement {
            azimuth: 0.71,
            elevation: 0.19,
            left: vec![gain, 0.13, -0.17, 0.09],
            right: vec![0.0, gain, 0.31, -0.11],
        }],
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap()
}

#[test]
fn measured_snapshot_validates_custom_dataset_and_state_before_mutating() {
    let mut original = MeasuredHrtf::new(dataset(0.7)).unwrap();
    original.set_direction(0.71, 0.19);
    for _ in 0..13 {
        original.process([0.37, -0.17]);
    }
    original.set_direction(0.21, -0.3);
    original.process([-0.5, 0.13]);
    let bytes = save(original.as_ref());
    for fault in 0..10 {
        let mut recorded: State = snapshot::read(Spatializer::Hrtf, &bytes).unwrap();
        match fault {
            0 => recorded.cursor = recorded.history.len(),
            1 => recorded.transition = 49,
            2 => recorded.history[0][0] = f32::NAN,
            3 => {
                recorded.filter.pop();
            }
            4 => recorded.target[0][0] = f32::INFINITY,
            5 => recorded.direction = Some(Vec3::ZERO),
            6 => recorded.direction = None,
            7 => recorded.dataset.responses = None,
            8 => recorded.dataset.responses.as_mut().unwrap()[0].samples[0][0] = 0.9,
            9 => recorded.dataset.sample_rate = 44100,
            _ => unreachable!(),
        }
        let mut invalid = Vec::new();
        snapshot::write(Spatializer::Hrtf, recorded, &mut invalid).unwrap();
        let operations =
            acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
                assert_eq!(
                    original.restore_snapshot(&invalid),
                    Err(DspSnapshotError::InvalidState),
                    "fault {fault}"
                );
            });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert_eq!(save(original.as_ref()), bytes);
    }
    assert_eq!(
        MeasuredHrtf::new(dataset(0.8))
            .unwrap()
            .restore_snapshot(&bytes),
        Err(DspSnapshotError::InvalidState)
    );
    assert_eq!(
        PanningSpatializer::default().restore_snapshot(&bytes),
        Err(DspSnapshotError::InvalidState)
    );
    let mut restored = MeasuredHrtf::new(dataset(0.7)).unwrap();
    restored.set_direction(-0.8, 0.6);
    for _ in 0..11 {
        restored.process([-0.2, 0.9]);
    }
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        restored.restore_snapshot(&bytes).unwrap();
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    for _ in 0..173 {
        assert_eq!(original.process([0.3, -0.2]), restored.process([0.3, -0.2]));
    }
    original.set_direction(-0.17, -0.39);
    restored.set_direction(-0.17, -0.39);
    for _ in 0..71 {
        assert_eq!(original.process([0.7, -0.1]), restored.process([0.7, -0.1]));
    }
}

#[test]
fn measured_snapshot_rejects_rate_changes_wrong_kind_and_trailing_or_truncated_data() {
    let mut original = MeasuredHrtf::new(
        HrtfDataset::kemar(48000, &acacia_audio_core::AudioMemory::default()).unwrap(),
    )
    .unwrap();
    original.set_direction(0.3, 0.7);
    original.process([0.3; 2]);
    let bytes = save(original.as_ref());
    let mut extra = bytes.clone();
    extra.push(0);
    for invalid in [
        &bytes[..bytes.len() - 1],
        extra.as_slice(),
        save(&PanningSpatializer::default()).as_slice(),
    ] {
        let operations =
            acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
                assert_eq!(
                    original.restore_snapshot(invalid),
                    Err(DspSnapshotError::InvalidState)
                );
            });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert_eq!(save(original.as_ref()), bytes);
    }
    let mut other = MeasuredHrtf::new(
        HrtfDataset::kemar(44100, &acacia_audio_core::AudioMemory::default()).unwrap(),
    )
    .unwrap();
    let before = save(other.as_ref());
    assert_eq!(
        other.restore_snapshot(&bytes),
        Err(DspSnapshotError::InvalidState)
    );
    assert_eq!(save(other.as_ref()), before);
}

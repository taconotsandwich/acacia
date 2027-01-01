use super::*;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::{AudioClip, AudioError, AudioMemory};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

#[test]
fn graph_clip_box_admission_precedes_source_factory_and_failed_open_releases_storage() {
    let clip = AudioClip::buffered(vec![0.3; 73].into(), 24_000, 1, 73, 73.0 / 24_000.0);
    let memory = AudioMemory::default();
    memory.set_limit(None, size_of::<MixerGraphClip>() as u64 - 1).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            MixerGraphClip::with_source(&clip, 48_000, false, true, &memory, || panic!(
                "source opened without budget"
            )),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, u64::MAX).unwrap();
    let mut opened = false;
    assert!(matches!(
        MixerGraphClip::with_source(&clip, 48_000, false, true, &memory, || {
            opened = true;
            Err(AudioError::CommandQueueFull)
        }),
        Err(AudioError::CommandQueueFull)
    ));
    assert!(opened);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn a_graph_clip_snapshot_resumes_only_at_the_rate_it_was_taken() {
    let samples: Vec<f32> = (0..64).map(|frame| frame as f32 / 64.0).collect();
    let clip = AudioClip::buffered(samples.into(), 48_000, 1, 64, 64.0 / 48_000.0);
    let memory = AudioMemory::default();
    let mut played = MixerGraphClip::new(&clip, 48_000, false, true, None, &memory).unwrap();
    let mut expected = [0.0];
    for sample in 0..5 {
        played.sample(sample, 1.0, &mut expected);
    }
    let mut bytes = Vec::new();
    assert_eq!(played.write_snapshot(&mut bytes).unwrap(), bytes.len());
    let mut resumed = MixerGraphClip::new(&clip, 48_000, false, true, None, &memory).unwrap();
    resumed.load_snapshot(&bytes).unwrap();
    let mut actual = [f32::NAN];
    assert_eq!(
        resumed.sample(5, 1.0, &mut actual),
        played.sample(5, 1.0, &mut expected)
    );
    assert_eq!(actual, expected);
    let mut other = MixerGraphClip::new(&clip, 44_100, false, true, None, &memory).unwrap();
    assert!(other.load_snapshot(&bytes).is_err());
}

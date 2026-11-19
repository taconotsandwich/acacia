use super::*;
use crate::test_allocation::measure_memory_operations;
use crate::voice::time_stretch::PreparedTimeStretch;

#[test]
fn vocoder_plan_storage_covers_internal_buffers_and_preparation_allocations() {
    for (channels, window) in [(1, 512), (1, 2048), (2, 4096)] {
        let memory = AudioMemory::default();
        let resampling = ResampleScratch::new(&memory).unwrap();
        let baseline = memory.usage(None).reserved_bytes;
        let mut processor = None;
        let operations = measure_memory_operations(|| {
            processor = Some(TimePitchProcessor::new(channels, 48_000, window, &memory).unwrap());
        });
        let admitted = memory.usage(None).reserved_bytes - baseline;
        assert!(
            operations.allocated_bytes <= admitted,
            "{channels} channels/{window} frames: allocated {} bytes, admitted {admitted}",
            operations.allocated_bytes
        );
        drop(processor);
        assert_eq!(memory.usage(None).reserved_bytes, baseline);
        drop(resampling);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
}

#[test]
fn time_pitch_owned_buffers_refuse_before_allocation_and_release_with_the_processor() {
    let memory = AudioMemory::default();
    for (channels, window) in [(1, 512), (2, 4096)] {
        memory.set_limit(None, 0).unwrap();
        let operations = measure_memory_operations(|| {
            assert!(matches!(
                TimePitchProcessor::new(channels, 48_000, window, &memory),
                Err(AudioError::MemoryBudget { .. })
            ));
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        memory.set_limit(None, u64::MAX).unwrap();
        let processor = TimePitchProcessor::new(channels, 48_000, window, &memory).unwrap();
        let bytes = memory.usage(None).reserved_bytes;
        assert!(bytes > ResampleScratch::storage_bytes() as u64);
        drop(processor);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
        memory.set_limit(None, bytes - 1).unwrap();
        let operations = measure_memory_operations(|| {
            assert!(matches!(
                TimePitchProcessor::new(channels, 48_000, window, &memory),
                Err(AudioError::MemoryBudget { .. })
            ));
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        memory.set_limit(None, bytes).unwrap();
        let mut processor = TimePitchProcessor::new(channels, 48_000, window, &memory).unwrap();
        let operations = measure_memory_operations(|| {
            let mut output = [0.0; 2];
            for index in 0..window * 3 {
                assert!(processor.push(
                    &[0.3, -0.1][..channels],
                    if index % 2 == 0 { 0.25 } else { 4.0 },
                    1.7
                ));
                while processor.pop(&mut output[..channels]).is_some() {}
            }
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert_eq!(memory.usage(None).reserved_bytes, bytes);
        drop(processor);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
}

#[test]
fn time_stretch_preparation_admits_mapping_and_releases_partial_preparation() {
    let memory = AudioMemory::default();
    let options = crate::TimeStretchOptions::default();
    memory.set_limit(None, 0).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            PreparedTimeStretch::new(options, 2, 48_000, &memory),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    memory.set_limit(None, u64::MAX).unwrap();
    let prepared = PreparedTimeStretch::new(options, 2, 48_000, &memory).unwrap();
    let bytes = memory.usage(None).reserved_bytes;
    assert!(bytes > size_of::<PreparedTimeStretch>() as u64);
    drop(prepared);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, bytes - 1).unwrap();
    assert!(matches!(
        PreparedTimeStretch::new(options, 2, 48_000, &memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, bytes).unwrap();
    let prepared = PreparedTimeStretch::new(options, 2, 48_000, &memory).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(prepared);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

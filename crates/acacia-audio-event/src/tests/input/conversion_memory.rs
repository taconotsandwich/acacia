use super::*;
use acacia_audio_core::AudioError;

use acacia_audio_core::{AudioMemory, AudioMemoryCategory};
use acacia_audio_device::AudioInputSession;
#[cfg(test)]
use acacia_audio_mixer::input::ring::construction::capture_ring;

#[test]
fn converter_admission_precedes_storage_and_tracks_each_live_owner() {
    for channels in [1, 9, 64] {
        let memory = AudioMemory::default();
        memory
            .set_limit(Some(AudioMemoryCategory::Streams), 0)
            .unwrap();
        let mut bytes = 0;
        let operations =
            acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
                match Converter::new(44_100, 48_000, channels, 2, Some(&memory)) {
                    Err(AudioError::MemoryBudget {
                        category: Some(AudioMemoryCategory::Streams),
                        requested,
                        available: 0,
                    }) => bytes = requested,
                    _ => panic!("conversion did not preserve its memory admission error"),
                }
            });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert!(bytes > 0);
        memory
            .set_limit(Some(AudioMemoryCategory::Streams), bytes)
            .unwrap();
        let converter = Converter::new(44_100, 48_000, channels, 2, Some(&memory)).unwrap();
        assert_eq!(
            memory
                .usage(Some(AudioMemoryCategory::Streams))
                .reserved_bytes,
            bytes
        );
        assert_eq!(
            memory.usage(None).reserved_bytes,
            bytes + {
                let memory = acacia_audio_core::AudioMemory::default();
                let _scratch = acacia_audio_core::resample::ResampleScratch::new(&memory).unwrap();
                memory.usage(None).reserved_bytes
            }
        );
        assert!(matches!(
            Converter::new(44_100, 48_000, channels, 2, Some(&memory)),
            Err(AudioError::MemoryBudget { .. })
        ));
        drop(converter);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
}

#[test]
fn matching_capture_format_needs_no_conversion_reservation() {
    let memory = AudioMemory::default();
    memory
        .set_limit(Some(AudioMemoryCategory::Streams), 0)
        .unwrap();
    let format = format(48_000, 64, 48_000, 64);
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        assert!(
            Converter::between(&format, Some(&memory))
                .unwrap()
                .is_none()
        );
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    assert_eq!(memory.usage(None).rejected_allocations, 0);
}

#[test]
fn input_session_uses_capture_budget_for_delivered_format_conversion() {
    let memory = AudioMemory::default();
    let (writer, reader) = capture_ring(256, 1, 44_100, clock(48_000), &memory).unwrap();
    let ring_bytes = memory.usage(None).reserved_bytes;
    memory
        .set_limit(Some(AudioMemoryCategory::Streams), ring_bytes)
        .unwrap();
    assert!(matches!(
        AudioInputSession::with_capture(reader, format(44_100, 1, 48_000, 2)),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, ring_bytes);
    drop(writer);
    assert_eq!(memory.usage(None).reserved_bytes, 0);

    memory
        .set_limit(Some(AudioMemoryCategory::Streams), u64::MAX)
        .unwrap();
    let (writer, reader) = capture_ring(256, 1, 44_100, clock(48_000), &memory).unwrap();
    let mut session =
        AudioInputSession::with_capture(reader, format(44_100, 1, 48_000, 2)).unwrap();
    assert!(memory.usage(None).reserved_bytes > ring_bytes);
    session.stop();
    assert_eq!(memory.usage(None).reserved_bytes, ring_bytes);
    drop(session);
    drop(writer);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

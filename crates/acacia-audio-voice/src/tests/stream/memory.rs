use super::*;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};

#[test]
fn admission_charges_both_ring_and_decoded_storage_before_allocating() {
    let memory = AudioMemory::default();
    let category = Some(AudioMemoryCategory::Streams);
    memory.set_limit(category, 127).unwrap();
    assert!(matches!(
        streaming_voice_with_capacity(1000, 2, 8, 8, None, Some(&memory)),
        Err(AudioError::MemoryBudget {
            category: Some(AudioMemoryCategory::Streams),
            requested: 128,
            ..
        })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(category, 128).unwrap();
    let (producer, consumer) =
        streaming_voice_with_capacity(1000, 2, 8, 8, None, Some(&memory)).unwrap();
    assert_eq!(memory.usage(category).reserved_bytes, 128);
    drop(producer);
    assert_eq!(memory.usage(None).reserved_bytes, 128);
    drop(consumer);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn replacement_charge_follows_the_storage_through_callback_handoff() {
    let memory = AudioMemory::default();
    memory.set_limit(None, 127).unwrap();
    let (mut producer, consumer) =
        streaming_voice_with_capacity(1000, 1, 8, 8, None, Some(&memory)).unwrap();
    let mut source = consumer.claim();
    producer.write_interleaved(&[0.25; 8]);
    assert!(matches!(
        producer.try_resize_buffer(16),
        Err(AudioError::MemoryBudget { category: None, .. })
    ));
    assert_eq!(producer.capacity_frames(), 8);
    assert_eq!(producer.buffered_frames(), 8);
    assert_eq!(memory.usage(None).reserved_bytes, 64);
    memory.set_limit(None, 128).unwrap();
    assert!(producer.try_resize_buffer(16).unwrap());
    assert_eq!(memory.usage(None).reserved_bytes, 128);
    let mut output = [0.0; 8];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        assert_eq!(source.read_interleaved(&mut output, 8).frames_read, 8);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(output, [0.25; 8]);
    assert_eq!(memory.usage(None).reserved_bytes, 128);
    producer.write_interleaved(&[]);
    assert_eq!(memory.usage(None).reserved_bytes, 96);
    drop(producer);
    assert_eq!(memory.usage(None).reserved_bytes, 96);
    drop(source);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    assert_eq!(memory.usage(None).peak_bytes, 128);
}

#[test]
fn abandoned_preparation_and_unclaimed_replacement_release_their_own_storage() {
    let memory = AudioMemory::default();
    let (mut producer, consumer) =
        streaming_voice_with_capacity(1000, 1, 8, 8, None, Some(&memory)).unwrap();
    let prepared = producer.prepare_buffer(16).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, 128);
    drop(prepared);
    assert_eq!(memory.usage(None).reserved_bytes, 64);
    assert!(producer.try_resize_buffer(16).unwrap());
    drop(producer);
    assert_eq!(memory.usage(None).reserved_bytes, 128);
    drop(consumer);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

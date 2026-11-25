use super::*;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

#[test]
fn transport_admission_rejects_before_allocating_queues_or_pcm() {
    let memory = AudioMemory::default();
    memory
        .set_limit(Some(AudioMemoryCategory::Streams), 0)
        .unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            storage::Storage::new(&memory, 256, 12, 2, 2),
            Err(AudioError::MemoryBudget { available: 0, .. })
        ));
        assert!(matches!(
            storage::Storage::new(&memory, usize::MAX, 64, 2, 2),
            Err(AudioError::InvalidParameter {
                name: "output transport",
                ..
            })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn refused_transport_growth_preserves_queued_pcm_and_retries_after_budget_increase() {
    let (mut producer, mut consumer, sender, control) = tests::bridge(8);
    tests::play(
        &sender,
        &control,
        (0..256).map(|n| n as f32).collect(),
        48_000,
        acacia_audio_mixer::command::VoiceStart::default(),
    );
    producer.pump();
    let memory = control.memory.clone();
    let before = memory.usage(None).reserved_bytes;
    let streams = memory
        .usage(Some(AudioMemoryCategory::Streams))
        .reserved_bytes;
    memory
        .set_limit(Some(AudioMemoryCategory::Streams), streams)
        .unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            producer.prepare_callback(&mut consumer, 40),
            Err(AudioError::MemoryBudget { available: 0, .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, before);
    assert_eq!(producer.ready.buffer().capacity(), 2);
    let mut first = [0.0; 13];
    assert_eq!(consumer.render(&mut first), 0);
    assert_eq!(first, std::array::from_fn(|index| index as f32));
    memory
        .set_limit(Some(AudioMemoryCategory::Streams), u64::MAX)
        .unwrap();
    producer.prepare_callback(&mut consumer, 40).unwrap();
    assert_eq!(producer.ready.buffer().capacity(), 11);
    let mut resumed = [0.0; 40];
    let operations = measure_memory_operations(|| {
        assert_eq!(consumer.render(&mut resumed), 0);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(resumed, std::array::from_fn(|index| (13 + index) as f32));
    assert!(memory.usage(None).reserved_bytes > before);
    drop(producer);
    assert!(memory.usage(None).reserved_bytes > 0);
    drop(consumer);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

use crate::event::transition_status::TransitionProgress;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
use acacia_audio_voice::voice::stream::StreamingVoiceConsumerInternal;
use acacia_audio_voice::voice::{
    group::{GroupStart, MAX_GROUP_VOICES},
    stream::streaming_voice_with_latency,
};
use std::sync::Arc;

#[test]
fn gate_admission_retains_its_charge_until_the_last_owner_releases_it() {
    let memory = AudioMemory::default();
    memory.set_limit(Some(AudioMemoryCategory::Dsp), 0).unwrap();
    assert!(matches!(
        GroupStart::new(std::iter::empty(), &memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX)
        .unwrap();
    let gate = Arc::new(GroupStart::new(std::iter::empty(), &memory).unwrap());
    let bytes = memory.usage(None).reserved_bytes;
    assert_eq!(
        bytes,
        acacia_audio_core::memory::arc_storage_bytes::<GroupStart>() as u64
    );
    let clone = Arc::clone(&gate);
    drop(gate);
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(clone);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn progress_admission_preserves_its_gate_on_refusal_and_retains_shared_ownership() {
    let memory = AudioMemory::default();
    let gate = Arc::new(GroupStart::new(std::iter::empty(), &memory).unwrap());
    let baseline = memory.usage(None).reserved_bytes;
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), baseline)
        .unwrap();
    assert!(matches!(
        TransitionProgress::new(Arc::clone(&gate), 100, &memory),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    assert_eq!(Arc::strong_count(&gate), 1);
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX)
        .unwrap();
    let progress = Arc::new(TransitionProgress::new(Arc::clone(&gate), 100, &memory).unwrap());
    let bytes = memory.usage(None).reserved_bytes;
    assert_eq!(
        bytes - baseline,
        acacia_audio_core::memory::arc_storage_bytes::<TransitionProgress>() as u64
    );
    let observation = Arc::clone(&progress);
    drop((progress, gate));
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(observation);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn producer_prerequisites_use_admitted_owner_storage() {
    let memory = AudioMemory::default();
    let mut producers = Vec::new();
    let mut signals = Vec::new();
    for _ in 0..MAX_GROUP_VOICES + 1 {
        let (producer, stream) = streaming_voice_with_latency(48_000, 1, 10).unwrap();
        signals.push(stream.priming_signal());
        producers.push((producer, stream));
    }
    let gate = GroupStart::new(signals, &memory).unwrap();
    assert_eq!(
        memory.usage(None).reserved_bytes,
        acacia_audio_core::memory::arc_storage_bytes::<GroupStart>() as u64
    );
    assert!(!gate.primed());
    for (producer, _) in &mut producers {
        producer.finish();
    }
    assert!(gate.primed());
    drop(gate);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

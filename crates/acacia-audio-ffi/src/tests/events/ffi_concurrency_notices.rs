use crate::events::notices::drain_audio_engine_events;
use acacia_audio_clock::DspClock;
use acacia_audio_clock::clock::scheduling::MAX_PENDING_NOTICES;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioMemory, AudioVoiceId};
use acacia_audio_device::event::concurrency::SharedConcurrency;
use acacia_audio_device::notices::PendingNotice;
use acacia_audio_device::{
    AudioConcurrencyDecision, AudioConcurrencyDecisionKind, AudioConcurrencyPlayback, AudioConcurrencyReason,
    AudioConcurrencyScope, AudioState,
};
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_events::{ArenaReader, EngineEventQueue, EventId};
use acacia_scripting_core::ffi::world_ptr::enter_world;
use std::sync::Arc;

fn notice(index: usize) -> PendingNotice {
    PendingNotice::ConcurrencyDecision(AudioConcurrencyDecision {
        kind: AudioConcurrencyDecisionKind::Rejected,
        playback: AudioConcurrencyPlayback::Voice(AudioVoiceId::from_raw(index as u32)),
        replacement: None,
        owner: acacia_audio_core::engine::owner_from_code(index as u64),
        scope: AudioConcurrencyScope::Group,
        name: format!("voice-{index}-聲"),
        reason: AudioConcurrencyReason::CountLimit,
        rule: None,
        dsp_sample: index as u64,
        sample_rate: 48_000,
    })
}

#[test]
fn concurrency_decisions_encode_inline_and_drain_through_engine_events() {
    let (sender, _receiver) = crossbeam_channel::bounded(1);
    let mut audio = AudioState::new(sender, &AudioMixerSettings::default());
    let shared = audio.concurrency().clone();
    let memory = audio.memory();
    let baseline = memory.usage(None).reserved_bytes;
    let count = MAX_PENDING_NOTICES.min(256);
    {
        let mut guard = shared.lock();
        for index in 0..count {
            guard.decisions.push(notice(index));
        }
    }
    let mut queue = EngineEventQueue::new();
    assert_eq!(audio.flush_concurrency_to_engine_queue(&mut queue), count);
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    let mut world = acacia_ecs::World::new();
    world.insert_resource(audio.into_audio());
    world.insert_resource(queue);
    enter_world(&mut world, |_| {
        let (events, arena) = drain_audio_engine_events();
        assert_eq!(events.len(), count);
        for (index, evt) in events.iter().enumerate() {
            assert_eq!(evt.event_id, EventId::AUDIO_CONCURRENCY_DECISION.0);
            assert_eq!(evt.source_id, index as u64);
            assert_eq!(evt.u64_aux, index as u64);
            let s = evt.payload_offset as usize;
            let e = s + evt.payload_len as usize;
            let mut r = ArenaReader::new(&arena[s..e]);
            assert_eq!(r.read_u8(), Some(AudioConcurrencyDecisionKind::Rejected as u8));
            assert_eq!(r.read_u8(), Some(1)); // Voice
            assert_eq!(r.read_u8(), Some(255)); // None
            assert_eq!(r.read_u8(), Some(AudioConcurrencyScope::Group as u8));
            assert_eq!(r.read_u8(), Some(AudioConcurrencyReason::CountLimit as u8));
            assert_eq!(r.read_u8(), Some(255)); // None rule
            assert_eq!(r.read_str(), Some(format!("voice-{index}-聲").as_str()));
        }
        assert!(drain_audio_engine_events().0.is_empty());
    })
    .expect("no world is bound");
    drop(world);
    drop(shared);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn refused_concurrency_storage_releases_earlier_controller_admission() {
    let memory = AudioMemory::default();
    let clock = Arc::new(DspClock::new(48_000));
    let shared = SharedConcurrency::new(clock.clone(), &memory).unwrap();
    let bytes = memory.usage(None).reserved_bytes;
    drop(shared);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, bytes - 1).unwrap();
    assert!(matches!(
        SharedConcurrency::new(clock.clone(), &memory),
        Err(acacia_audio_core::AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, bytes).unwrap();
    let shared = SharedConcurrency::new(clock, &memory).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(shared);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

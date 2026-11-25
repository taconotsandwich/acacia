use crate::device::concurrency_notices::{
    acacia_audio_concurrency_decision_get, acacia_audio_concurrency_decision_get_name,
};
use acacia_audio_clock::DspClock;
use acacia_audio_core::{AudioMemory, VoiceId};
use acacia_audio_device::event::concurrency::MAX_POLLED_DECISIONS;
use acacia_audio_device::{AudioNotice, AudioState, ConcurrencyDecision, ConcurrencyPlayback};
use acacia_audio_device::{ConcurrencyDecisionKind, ConcurrencyReason, ConcurrencyScope};
use acacia_audio_event::AudioEvents;
use acacia_audio_mixer::config::AudioConfig;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use std::sync::Arc;

fn notice(index: usize) -> AudioNotice {
    AudioNotice::ConcurrencyDecision(ConcurrencyDecision {
        kind: ConcurrencyDecisionKind::Rejected,
        playback: ConcurrencyPlayback::Voice(VoiceId(index as u32)),
        replacement: None,
        owner: index as u64,
        scope: ConcurrencyScope::Group,
        name: format!("voice-{index}-聲"),
        reason: ConcurrencyReason::CountLimit,
        rule: None,
        dsp_sample: index as u64,
        sample_rate: 48_000,
    })
}

#[test]
fn full_managed_notice_batches_reuse_admitted_storage_and_retain_payloads() {
    let (sender, _receiver) = crossbeam_channel::bounded(1);
    let audio = AudioState::new(sender, &AudioConfig::default());
    let shared = audio.concurrency().clone();
    let memory = audio.memory();
    let events = AudioEvents::new(&audio, 1, 0).unwrap();
    let mut world = acacia_ecs::World::new();
    world.insert_resource(audio);
    world.insert_resource(events);
    let baseline = memory.usage(None).reserved_bytes;
    let sentinel = FfiAudioNotice {
        kind: 255,
        input_session: 0,
        instance: 0,
        index: u32::MAX,
        bar: 0,
        beat: 0.0,
        dsp_sample: 0,
        sample_rate: 0,
        position: 0.0,
    };
    let mut output = vec![sentinel; MAX_POLLED_DECISIONS + 1];
    enter_world(&mut world, |scope| {
        // Initialize generic World/FFI lookup bookkeeping with no queued audio
        // payloads. This cannot grow or warm the decision storage under test.
        // SAFETY: `output` holds at least one writable notice.
        let polled =
            unsafe { crate::events::notices::acacia_audio_poll_notices(output.as_mut_ptr(), 1) };
        assert_eq!(polled, 0);
        for _ in 0..2 {
            memory.set_limit(None, u64::MAX).unwrap();
            let mut name_bytes = 0_u64;
            for index in 0..MAX_POLLED_DECISIONS {
                let notice = notice(index);
                let AudioNotice::ConcurrencyDecision(decision) = &notice else {
                    unreachable!()
                };
                name_bytes += decision.name.capacity() as u64;
                if index < MAX_POLLED_DECISIONS / 2 {
                    scope.with_mut(|world| {
                        world
                            .resource_mut::<AudioEvents>()
                            .push_managed_notice(notice);
                    });
                } else {
                    shared.lock().decisions.push_managed(notice);
                }
            }
            memory
                .set_limit(None, memory.usage(None).reserved_bytes)
                .unwrap();
            let capacity = output.len() as i32;
            let measured =
                acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
                    // SAFETY: `output` holds `capacity` writable notices.
                    let polled = unsafe {
                        crate::events::notices::acacia_audio_poll_notices(
                            output.as_mut_ptr(),
                            capacity,
                        )
                    };
                    assert_eq!(polled, MAX_POLLED_DECISIONS as i32);
                });
            assert_eq!(measured.allocations, 0, "{measured:?}");
            assert_eq!(output[MAX_POLLED_DECISIONS].kind, 255);
            for (index, notice) in output[..MAX_POLLED_DECISIONS].iter().enumerate() {
                assert_eq!((notice.kind, notice.index), (12, index as u32));
                assert_eq!(notice.dsp_sample, index as u64);
            }
            let mut value = FfiAudioConcurrencyDecision {
                owner: u64::MAX,
                dsp_sample: 0,
                sample_rate: 0,
                playback: 0,
                replacement: 0,
                playback_kind: 0,
                replacement_kind: 0,
                kind: 0,
                scope: 0,
                reason: 0,
                rule: 0,
            };
            let mut name = [0; 64];
            for index in [0, MAX_POLLED_DECISIONS / 2, MAX_POLLED_DECISIONS - 1] {
                assert_eq!(
                    acacia_audio_concurrency_decision_get(index as u32, Out::from(&mut value)),
                    StatusCode::Ok
                );
                assert_eq!(value.owner, index as u64);
                // SAFETY: `name` is writable for the 64 bytes passed with it.
                let length = unsafe {
                    acacia_audio_concurrency_decision_get_name(index as u32, name.as_mut_ptr(), 64)
                };
                assert_eq!(
                    &name[..length as usize],
                    format!("voice-{index}-聲").as_bytes()
                );
            }
            assert_eq!(memory.usage(None).reserved_bytes, baseline + name_bytes);
        }
        // SAFETY: `output` holds at least one writable notice.
        let polled =
            unsafe { crate::events::notices::acacia_audio_poll_notices(output.as_mut_ptr(), 1) };
        assert_eq!(polled, 0);
    })
    .expect("no world is bound");
    assert_eq!(shared.lock().polled_decisions.len(), 0);
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    drop(world);
    drop(shared);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn refused_polling_storage_releases_earlier_controller_admission() {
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

use acacia_audio_device::event::concurrency::SharedConcurrency;
use acacia_scripting_core::FfiAudioConcurrencyDecision;
use acacia_scripting_core::FfiAudioNotice;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;

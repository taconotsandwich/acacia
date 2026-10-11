use super::*;
use crate::{AudioClip, AudioError, AudioMemoryCategory, Fade, PlaybackState};

fn setup() -> (
    AudioState,
    crossbeam_channel::Receiver<AudioCommand>,
    AudioClip,
) {
    let config = AudioConfig {
        physical_voices: 2,
        virtual_voices: 8,
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(4);
    let state = AudioState::new(tx, &config);
    let clip = AudioClip::buffered(Arc::from([0.25; 64]), 48_000, 1, 64, 64.0 / 48_000.0);
    state.banks().admit([&clip]).unwrap();
    (state, rx, clip)
}

#[test]
fn voice_storage_refusal_precedes_every_start_path() {
    for kind in 0..4 {
        let (mut state, rx, clip) = setup();
        let memory = state.memory();
        let before = memory.usage(None).reserved_bytes;
        let dsp = memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes;
        memory
            .set_limit(Some(AudioMemoryCategory::Dsp), dsp)
            .unwrap();
        let options = PlayOptions::default();
        let result = match kind {
            0 => state.play(&clip, &options).map(drop),
            1 => state
                .play_event_voice(&clip, &options, false, Default::default())
                .map(drop),
            2 => state
                .play_event_group(
                    &[(&clip, options.clone()), (&clip, options)],
                    false,
                    Default::default(),
                )
                .map(drop),
            _ => {
                let (_producer, consumer) =
                    crate::streaming_voice_with_latency(48_000, 1, 10).unwrap();
                state
                    .play_stream(
                        consumer,
                        crate::state::stream::StreamPlay {
                            ambisonic: None,
                            retiring: None,
                            concurrency: Default::default(),
                            bus: crate::BusId(0),
                            volume: 1.0,
                            priority: 128,
                            fade_in: Fade::NONE,
                        },
                    )
                    .map(drop)
            }
        };
        let expected = 2 * size_of::<(VoiceId, TrackedVoice)>() as u64;
        assert!(
            matches!(result, Err(AudioError::MemoryBudget {
            category: Some(AudioMemoryCategory::Dsp), requested, available: 0,
        }) if requested == expected),
            "start kind {kind}"
        );
        assert!(rx.is_empty());
        assert_eq!(state.voice_pool.virtual_count(), 0);
        assert!(state.tracked_voices.is_empty());
        assert_eq!(memory.usage(None).reserved_bytes, before);
    }
}

#[test]
fn failed_growth_preserves_existing_voices_and_queue_failure_releases_preparation() {
    let (mut state, rx, clip) = setup();
    let options = PlayOptions::default();
    let first = state.play(&clip, &options).unwrap();
    let second = state.play(&clip, &options).unwrap();
    drop(rx.try_iter().collect::<Vec<_>>());
    let memory = state.memory();
    let before = memory.usage(None).reserved_bytes;
    let dsp = memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes;
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), dsp)
        .unwrap();
    assert!(matches!(
        state.play(&clip, &options),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert!(rx.is_empty());
    assert_eq!(state.voice_pool.virtual_count(), 2);
    assert_eq!(state.tracked_voices.len(), 2);
    assert_eq!(
        state.voice_state(first),
        crate::voice::source::VoiceState::Playing
    );
    assert_eq!(
        state.voice_state(second),
        crate::voice::source::VoiceState::Playing
    );
    assert_eq!(memory.usage(None).reserved_bytes, before);

    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX)
        .unwrap();
    while !rx.is_full() {
        state
            .try_send(AudioCommand::SetMasterVolume { volume: 1.0 })
            .unwrap();
    }
    assert!(matches!(
        state.play(&clip, &options),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(memory.usage(None).reserved_bytes, before);
    assert_eq!(state.voice_pool.virtual_count(), 2);
    assert_eq!(state.tracked_voices.len(), 2);
    drop(rx.try_iter().collect::<Vec<_>>());

    let third = state.play(&clip, &options).unwrap();
    drop(rx.try_iter().collect::<Vec<_>>());
    assert!(memory.usage(None).reserved_bytes > before);
    for id in [first, second, third] {
        state
            .voice_monitor(id)
            .unwrap()
            .update(PlaybackState::Stopped, 0);
    }
    state.reconcile_voices();
    assert!(state.tracked_voices.is_empty());
    assert_eq!(state.voice_pool.virtual_count(), 0);
    assert!(memory.usage(None).reserved_bytes < before);
    drop((state, rx, clip));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn rejected_transition_restores_sources_and_does_not_retain_table_growth() {
    let (mut state, rx, clip) = setup();
    let options = PlayOptions::default();
    let (old, _) = state
        .play_event_group(
            &[(&clip, options.clone()), (&clip, options.clone())],
            false,
            Default::default(),
        )
        .unwrap();
    drop(rx.try_iter().collect::<Vec<_>>());
    let memory = state.memory();
    let before = memory.usage(None).reserved_bytes;
    let dsp = memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes;
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), dsp)
        .unwrap();
    for overlap in [false, true] {
        let result = state.transition_event_group(
            &old,
            &[(&clip, options.clone()), (&clip, options.clone())],
            false,
            false,
            Fade::linear(0.1),
            Default::default(),
            crate::TransitionLatePolicy::WaitForReady,
            overlap,
            None,
        );
        assert!(matches!(result, Err(AudioError::MemoryBudget { .. })));
        assert!(rx.is_empty());
        assert_eq!(state.voice_pool.virtual_count(), 2);
        assert_eq!(state.tracked_voices.len(), 2);
        for &id in &old {
            assert_eq!(
                state.voice_state(id),
                crate::voice::source::VoiceState::Playing
            );
        }
        assert_eq!(memory.usage(None).reserved_bytes, before);
    }
}

#[test]
fn grouped_command_budget_refusal_rolls_back_and_retry_releases_queued_storage() {
    let (mut state, rx, clip) = setup();
    let memory = state.memory();
    let before = memory.usage(None).reserved_bytes;
    let dsp = memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes;
    let growth = state.tracked_voices.prepare_growth(2, &memory).unwrap();
    let preparing = memory.usage(None).reserved_bytes - before;
    drop(growth);
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), dsp + preparing)
        .unwrap();
    let layers = [
        (&clip, PlayOptions::default()),
        (&clip, PlayOptions::default()),
    ];
    let bytes = (2 * size_of::<Option<AudioCommand>>()) as u64;
    assert!(matches!(
        state.play_event_group(&layers, false, Default::default()),
        Err(AudioError::MemoryBudget { requested, available: 0, .. }) if requested == bytes
    ));
    assert!(rx.is_empty());
    assert_eq!(state.voice_pool.virtual_count(), 0);
    assert_eq!(memory.usage(None).reserved_bytes, before);
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX)
        .unwrap();
    let (voices, gate) = state
        .play_event_group(&layers, false, Default::default())
        .unwrap();
    assert_eq!(voices.len(), 2);
    let command = rx.try_recv().unwrap();
    drop((state, clip, gate, rx));
    assert!(memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes >= bytes);
    drop(command);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn transition_payload_budget_failure_restores_sources_and_retry_keeps_storage_until_release() {
    for bridge_frames in [None, Some(64)] {
        let (mut state, rx, clip) = setup();
        let layers = [
            (&clip, PlayOptions::default()),
            (&clip, PlayOptions::default()),
        ];
        let (old, gate) = state
            .play_event_group(&layers, false, Default::default())
            .unwrap();
        drop((rx.try_recv().unwrap(), gate));
        let memory = state.memory();
        let before = memory.usage(None).reserved_bytes;
        let dsp = memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes;
        let checkpoint = state.voice_pool.checkpoint().unwrap();
        let growth = state.tracked_voices.prepare_growth(2, &memory).unwrap();
        let preparing = memory.usage(None).reserved_bytes - before;
        drop((checkpoint, growth));
        memory
            .set_limit(Some(AudioMemoryCategory::Dsp), dsp + preparing)
            .unwrap();
        let bytes = (size_of::<crate::command::VoiceTransition>()
            + 2 * size_of::<Option<crate::mixer::state::ActiveVoice>>()
            + (old.len() + usize::from(bridge_frames.is_some())) * size_of::<VoiceId>())
            as u64;
        let transition = |state: &mut AudioState| {
            state.transition_event_group(
                &old,
                &layers,
                false,
                false,
                Fade::linear(0.01),
                Default::default(),
                crate::TransitionLatePolicy::WaitForReady,
                false,
                bridge_frames,
            )
        };
        assert!(matches!(
            transition(&mut state),
            Err(AudioError::MemoryBudget { requested, available: 0, .. }) if requested == bytes
        ));
        assert!(rx.is_empty());
        assert_eq!(state.voice_pool.virtual_count(), 2);
        assert_eq!(state.tracked_voices.len(), 2);
        for &id in &old {
            assert_eq!(
                state.voice_state(id),
                crate::voice::source::VoiceState::Playing
            );
        }
        assert_eq!(memory.usage(None).reserved_bytes, before);
        memory
            .set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX)
            .unwrap();
        let (ids, progress) = transition(&mut state).unwrap();
        assert_eq!(ids.len(), 2);
        let command = rx.try_recv().unwrap();
        drop((state, clip, progress, rx));
        assert!(memory.usage(Some(AudioMemoryCategory::Dsp)).reserved_bytes >= bytes);
        drop(command);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
}

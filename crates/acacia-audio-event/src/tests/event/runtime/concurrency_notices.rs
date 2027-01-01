use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioConcurrencyOptions;
use acacia_audio_core::AudioRenderState;
use acacia_audio_device::AudioConcurrencyDecision;
use acacia_audio_device::AudioConcurrencyDecisionKind;
use acacia_audio_device::AudioConcurrencyPlayback;
use acacia_audio_device::AudioConcurrencyReason;
use acacia_audio_device::AudioConcurrencyScope;
use acacia_audio_device::ConcurrencyDiagnostics;
use acacia_audio_device::notices::PendingNotice;
use acacia_audio_event_model::StealingMode;
use acacia_audio_mixer::event::concurrency::AudioConcurrencyRule;
use acacia_audio_mixer::event::concurrency::AudioConcurrencySettings;
use acacia_audio_mixer::state::options::AudioPlayOptions;

#[test]
fn rejection_notices_identify_the_policy_and_attempt_without_mutating_playback() {
    for (rule, protected, reason) in [
        (
            AudioConcurrencyRule::PreventNew,
            false,
            AudioConcurrencyReason::CountLimit,
        ),
        (
            AudioConcurrencyRule::StopOldest,
            true,
            AudioConcurrencyReason::ProtectedMembers,
        ),
        (
            AudioConcurrencyRule::StopLowestPriority,
            false,
            AudioConcurrencyReason::Priority,
        ),
    ] {
        let mut h = Harness::new(16);
        h.clip("tone", 48_000);
        h.audio.configure_concurrency("shared", settings(rule)).unwrap();
        let clip = h.clips["tone"].get().unwrap();
        let voice = h
            .audio
            .play(
                &*clip,
                &AudioPlayOptions {
                    priority: acacia_audio_core::AudioPriority::new(200),
                    concurrency: AudioConcurrencyOptions {
                        groups: vec!["shared".into()],
                        protected,
                        ..Default::default()
                    },
                    ..Default::default()
                },
            )
            .unwrap();
        h.engine.advance_clock(123);
        let event = create(&mut h, "incoming", &["shared"]);
        h.events
            .set_concurrency_owner(event, acacia_audio_core::engine::owner_from_code(u64::MAX))
            .unwrap();
        assert!(h.events.start(event, Quantization::Immediate).is_err());
        let notices: Vec<_> = h.audio.drain_concurrency_notices().collect();
        assert_eq!(
            notices,
            [AudioConcurrencyDecision {
                kind: AudioConcurrencyDecisionKind::Rejected,
                playback: AudioConcurrencyPlayback::Event(event),
                replacement: None,
                owner: acacia_audio_core::engine::owner_from_code(u64::MAX),
                scope: AudioConcurrencyScope::Group,
                name: "shared".into(),
                reason,
                rule: Some(rule),
                dsp_sample: 123,
                sample_rate: 48_000,
            }]
        );
        assert_eq!(h.audio.concurrency_diagnostics().rejected, 1);
        assert_eq!(h.audio.concurrency_diagnostics().stolen, 0);
        h.render(1);
        assert_eq!(
            h.audio.voice_monitor(voice).unwrap().read().state,
            AudioRenderState::Playing
        );
    }
}

#[test]
fn stealing_notices_are_committed_once_and_keep_the_victims_owner() {
    let mut h = Harness::new(1);
    h.clip("tone", 48_000);
    h.audio
        .configure_concurrency("shared", settings(AudioConcurrencyRule::StopOldest))
        .unwrap();
    let first = create(&mut h, "first", &["shared"]);
    h.events
        .set_concurrency_owner(first, acacia_audio_core::engine::owner_from_code(42))
        .unwrap();
    start(&mut h, first);
    let clip = h.clips["tone"].get().unwrap();
    let options = AudioPlayOptions {
        concurrency: AudioConcurrencyOptions {
            groups: vec!["shared".into()],
            owner: acacia_audio_core::engine::owner_from_code(99),
            ..Default::default()
        },
        ..Default::default()
    };
    h.audio.set_master_volume(1.0).unwrap();
    assert!(matches!(
        h.audio.play(&*clip, &options),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(h.audio.concurrency_diagnostics(), ConcurrencyDiagnostics::default());
    assert_eq!(h.audio.drain_concurrency_notices().count(), 0);
    h.render(1);
    let voice = h.audio.play(&*clip, &options).unwrap();
    h.tick();
    let notices: Vec<_> = h
        .events
        .drain_notices()
        .filter_map(|notice| match notice {
            PendingNotice::ConcurrencyDecision(decision) => Some(decision),
            _ => None,
        })
        .collect();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].kind, AudioConcurrencyDecisionKind::Stolen);
    assert_eq!(notices[0].playback, AudioConcurrencyPlayback::Event(first));
    assert_eq!(notices[0].replacement, Some(AudioConcurrencyPlayback::Voice(voice)));
    assert_eq!(notices[0].owner, acacia_audio_core::engine::owner_from_code(42));
    assert_eq!(h.audio.concurrency_diagnostics().stolen, 1);
    assert_eq!(h.audio.drain_concurrency_notices().count(), 0);
}

#[test]
fn a_later_group_veto_reports_only_rejection_and_event_limits_have_their_own_scope() {
    let mut h = Harness::new(16);
    h.audio
        .configure_concurrency("steal", settings(AudioConcurrencyRule::StopOldest))
        .unwrap();
    h.audio
        .configure_concurrency("reject", AudioConcurrencySettings::default())
        .unwrap();
    let first = create(&mut h, "a", &["steal"]);
    let second = create(&mut h, "b", &["reject"]);
    let incoming = create(&mut h, "c", &["steal", "reject"]);
    start(&mut h, first);
    start(&mut h, second);
    assert!(h.events.start(incoming, Quantization::Immediate).is_err());
    let notices: Vec<_> = h.audio.drain_concurrency_notices().collect();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].name, "reject");
    assert_eq!(notices[0].kind, AudioConcurrencyDecisionKind::Rejected);
    assert_eq!(h.audio.concurrency_diagnostics().stolen, 0);
    let mut definition = event("single-instance", &[]);
    definition.max_instances = 1;
    definition.stealing = StealingMode::None;
    let first = h.events.create(Arc::new(definition.clone())).unwrap();
    let second = h.events.create(Arc::new(definition)).unwrap();
    start(&mut h, first);
    assert!(h.events.start(second, Quantization::Immediate).is_err());
    let notice = h.audio.drain_concurrency_notices().next().unwrap();
    assert_eq!(notice.scope, AudioConcurrencyScope::Event);
    assert_eq!(notice.reason, AudioConcurrencyReason::EventLimit);
    assert_eq!(notice.name, "single-instance");
}

#[test]
fn notice_queue_is_bounded_and_publishes_all_retained_decisions_to_engine_queue() {
    let mut h = Harness::new(16);
    let event = create(&mut h, "pending", &["unknown"]);
    for _ in 0..4097 {
        assert!(h.events.start(event, Quantization::Immediate).is_err());
    }
    let diagnostics = h.audio.concurrency_diagnostics();
    assert_eq!(diagnostics.rejected, 4097);
    assert_eq!(diagnostics.dropped_notices, 1);
    assert_eq!(h.events.dropped_notices(), 1);
    let mut queue = acacia_events::EngineEventQueue::new();
    let drained: Vec<_> = h.audio.drain_concurrency_notices().collect();
    assert_eq!(drained.len(), 4096);
    for decision in drained {
        assert_eq!(decision.reason, AudioConcurrencyReason::UnknownGroup);
        assert!(h.events.publish_notice_to_engine_queue(
            &mut queue,
            &PendingNotice::ConcurrencyDecision(decision),
            48_000,
        ));
    }
    let mut batch = [acacia_events::FfiEngineEvent::default(); 4096];
    let info = queue.read_batch(
        acacia_events::EventDrainQuery {
            domain_mask: acacia_events::EventBlock::AUDIO_MASK,
            flags: acacia_events::DRAIN_FLAG_ADVANCE_CURSOR,
            ..Default::default()
        },
        &mut batch,
        &mut vec![0u8; 128 * 1024],
    );
    assert_eq!(info.read_count, 4096);
}

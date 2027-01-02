use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_clock::clock::beat_clock::BeatClockInternal;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_event_model::Instrument;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::event::AudioTransitionLatePolicy;
use acacia_audio_mixer::event::transition_status::AudioTransitionPhase::*;
use acacia_audio_mixer::event::transition_status::AudioTransitionStatus;
#[cfg(test)]
use acacia_audio_mixer::mixer::state::MixerEngine;

fn status(h: &Harness, id: AudioEventId) -> AudioTransitionStatus {
    h.events.transition_status(id).unwrap().unwrap()
}

#[test]
fn status_follows_renderer_commit_and_retains_the_actual_start_after_completion() {
    let mut h = Harness::new(16);
    let id = begin(&mut h, with_transition(true));
    assert_eq!(h.events.transition_status(id).unwrap(), None);
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    assert_eq!(
        status(&h, id),
        AudioTransitionStatus {
            cancellation_requested: false,
            phase: Preparing,
            late_policy: AudioTransitionLatePolicy::WaitForReady,
            destination_seconds: 0.75,
            start_sample: None,
        }
    );
    h.tick();
    assert_eq!(status(&h, id).phase, Preparing);
    assert_eq!(status(&h, id).start_sample, Some(24_000));
    h.render(1);
    assert_eq!(status(&h, id).phase, Scheduled);
    h.beat.set_bpm(60.0).unwrap();
    let at = h.beat.sample_for_beat(1.0);
    h.render(1);
    assert_eq!(status(&h, id).start_sample, Some(at));
    h.render((at - 1 - h.beat.clock_sample()) as usize);
    assert_eq!(status(&h, id).phase, Scheduled);
    while let Ok(command) = h.receiver.try_recv() {
        h.engine.apply_command(command).unwrap();
    }
    let mut output = [0.0; 512];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        h.engine.render(&mut output, 256, 2, 48_000)
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert!(h.beat.clock_sample() < at);
    assert_eq!(status(&h, id).phase, Started);
    assert_eq!(status(&h, id).start_sample, Some(at));
    h.beat.set_bpm(240.0).unwrap();
    h.engine.advance_clock(256);
    h.engine.drain_reclaims();
    h.tick();
    h.events.stop(id, AudioFade::IMMEDIATE).unwrap();
    h.tick();
    h.render(1);
    h.tick();
    assert_eq!(status(&h, id).phase, Started);
    h.events.start(id, Quantization::Immediate).unwrap();
    assert_eq!(h.events.transition_status(id).unwrap(), None);
    h.events.release(id).unwrap();
    assert!(h.events.transition_status(id).is_err());
    assert!(h.events.transition_status(AudioEventId::from_raw(u32::MAX)).is_err());
}

#[test]
fn a_retrying_request_stays_preparing_and_stop_preserves_cancellation() {
    for prepare in [false, true] {
        let mut h = Harness::new(1);
        let id = begin(&mut h, with_transition(false));
        h.events.trigger_transition(id, "to-chorus", None).unwrap();
        if prepare {
            h.audio.try_send(AudioCommand::SetMasterVolume { volume: 1.0 }).unwrap();
            h.tick();
            assert_eq!(status(&h, id).phase, Preparing);
            assert_eq!(status(&h, id).start_sample, Some(24_000));
            h.render(1);
            h.tick();
            h.render(1);
            assert_eq!(status(&h, id).phase, Scheduled);
        }
        h.events.stop(id, AudioFade::IMMEDIATE).unwrap();
        h.tick();
        h.render(1);
        h.tick();
        assert_eq!(h.events.state(id), EventState::Stopped);
        assert_eq!(status(&h, id).phase, Cancelled);
    }
}

#[test]
fn late_data_reports_waiting_or_a_committed_fade_then_the_actual_start() {
    for policy in [
        AudioTransitionLatePolicy::WaitForReady,
        AudioTransitionLatePolicy::KeepDeadline,
    ] {
        let mut h = Harness::new(16);
        let mut data = with_transition(true);
        data.timeline.transitions[0].quantization = Quantization::NextTick;
        let id = begin(&mut h, data);
        h.events.trigger_transition(id, "to-chorus", Some(policy)).unwrap();
        h.tick();
        let mut producer = super::super::layer_stream_seek::delay_replacement(&mut h, id, 1);
        h.render(256);
        let phase = if policy == AudioTransitionLatePolicy::WaitForReady {
            WaitingForData
        } else {
            Fading
        };
        assert_eq!(status(&h, id).phase, phase);
        assert_eq!(status(&h, id).late_policy, policy);
        producer.write_interleaved(&[0.5; 1_200]);
        h.render(192);
        assert_eq!(status(&h, id).phase, Started);
        assert_eq!(status(&h, id).start_sample, Some(272));
    }
}

#[test]
fn a_rejected_replacement_never_reports_started_and_survives_event_cleanup() {
    let mut h = Harness::new(16);
    let mut data = with_transition(true);
    data.timeline.transitions[0].fade = AudioFade::IMMEDIATE;
    let id = begin(&mut h, data);
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    h.tick();
    let mut engine = MixerEngine::new_from_config(&AudioMixerSettings {
        physical_voices: 1,
        virtual_voices: 1,
        ..Default::default()
    });
    engine.clock = h.audio.clock_handle();
    h.engine = engine;
    h.render(1);
    assert_eq!(status(&h, id).phase, Rejected);
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert_eq!(status(&h, id).phase, Rejected);
}

#[test]
fn preparation_errors_keep_rejected_status_and_invalid_requests_keep_the_previous_one() {
    let mut h = Harness::new(16);
    let id = begin(&mut h, with_transition(false));
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    assert!(h.events.trigger_transition(id, "missing", None).is_err());
    assert_eq!(status(&h, id).destination_seconds, 0.75);
    h.events.instance_mut(id).unwrap().pending_clip = None;
    h.tick();
    assert_eq!(status(&h, id).phase, Rejected);
    assert_eq!(status(&h, id).start_sample, Some(24_000));
    h.tick();
    h.render(1);
    h.tick();
    assert_eq!(status(&h, id).phase, Rejected);
    assert_eq!(status(&h, id).start_sample, Some(24_000));
}

#[test]
fn nested_parents_keep_the_childs_last_transition_after_its_retirement() {
    let mut h = Harness::new(16);
    h.clip("short", 48_000);
    let child = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&child);
    acacia_loader::engine::handle_set_loaded(
        &child,
        acacia_audio_event_model::AudioEvent::from(with_transition(false)),
    );
    h.definitions.insert("child".into(), child);
    let parent = definition(Instrument::Nested {
        event: "child".into(),
        inherit_bus: false,
        inherit_parameters: false,
        parameters: Default::default(),
    });
    let id = h.events.create(Arc::new(parent)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    h.render(16);
    h.tick();
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    assert_eq!(status(&h, id).phase, Preparing);
    h.tick();
    h.render(48_000);
    h.tick();
    assert_eq!(h.events.child(id).unwrap(), None);
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert_eq!(status(&h, id).phase, Started);
    assert_eq!(status(&h, id).start_sample, Some(24_000));
}

use super::*;
use acacia_audio_device::AudioEventDefinition;
use acacia_audio_device::Region;
use acacia_audio_mixer::clock::Quantization;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::event::AudioEventId;
use acacia_audio_mixer::event::transition_status::TransitionPhase;
use acacia_audio_mixer::state::options::PlayOptions;
use acacia_audio_mixer::voice::monitor::PlaybackState;
use acacia_audio_mixer::voice::source::VoiceState;

fn phase(h: &Harness, id: AudioEventId) -> TransitionPhase {
    h.events.transition_status(id).unwrap().unwrap().phase
}

fn cut() -> AudioEventDefinition {
    let mut definition = with_transition(true);
    definition.timeline.transitions[0].fade = Fade::NONE;
    definition
}

#[test]
fn cancelling_before_preparation_or_before_install_keeps_original_voices_and_slots() {
    for prepared in [false, true] {
        let mut h = Harness::with_config(
            AudioConfig {
                physical_voices: 2,
                virtual_voices: 2,
                ..Default::default()
            },
            16,
        );
        let id = begin(&mut h, cut());
        let old: Vec<_> = h
            .events
            .instance(id)
            .unwrap()
            .voices
            .iter()
            .map(|voice| voice.id)
            .collect();
        h.events.trigger_transition(id, "to-chorus", None).unwrap();
        if prepared {
            h.tick();
        }
        assert!(h.events.cancel_transition(id).unwrap());
        let operations =
            acacia_benchmark_support::counting_alloc::measure_memory_operations(|| h.tick());
        assert_eq!(operations.allocations, 0);
        assert_eq!(phase(&h, id), TransitionPhase::Cancelled);
        assert_eq!(
            h.events
                .instance(id)
                .unwrap()
                .voices
                .iter()
                .map(|voice| voice.id)
                .collect::<Vec<_>>(),
            old
        );
        assert_eq!(h.audio.voice_pool.virtual_count(), 2);
        let mut output = [0.0; 512];
        let operations =
            acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
                while let Ok(command) = h.receiver.try_recv() {
                    h.engine.apply_command(command).unwrap();
                }
                h.engine.render(&mut output, 256, 2, 48_000);
            });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        for value in output {
            super::super::layer_seek::level(value, 2.0);
        }
        h.engine.advance_clock(256);
        h.engine.drain_reclaims();
        h.tick();
        assert!((h.events.timeline_position(id) - 272.0 / 48_000.0).abs() < 1e-8);
        assert!(!h.events.cancel_transition(id).unwrap());
        let points: Vec<_> = (0..4096)
            .map(|index| h.beat.schedule_beat(&h.audio, index as f64).unwrap())
            .collect();
        assert_eq!(points.len(), 4096);
    }
}

#[test]
fn cancelling_an_unready_seek_resumes_the_actual_loop_cursor_and_live_controls() {
    let mut h = Harness::new(16);
    let mut data = with_transition(true);
    data.timeline.loop_region = Some(Region {
        name: "loop".into(),
        start: 0.1,
        end: 0.2,
    });
    let id = begin(&mut h, data);
    h.render(7_184);
    h.tick();
    let old = h.events.instance(id).unwrap().voices[0].id;
    h.events.set_timeline_position(id, 0.75).unwrap();
    h.tick();
    let _producer = super::super::layer_stream_seek::delay_replacement(&mut h, id, 1);
    h.render(4_800);
    h.tick();
    assert_eq!(h.events.timeline_position(id), 0.75);
    h.events.set_volume(id, 0.25).unwrap();
    h.tick();
    h.audio.set_pan(old, -1.0).unwrap();
    h.events.pause(id).unwrap();
    h.tick();
    assert!(h.render(48).iter().all(|value| *value == 0.0));
    h.tick();
    assert!(h.events.cancel_transition(id).unwrap());
    h.tick();
    assert_eq!(phase(&h, id), TransitionPhase::Cancelled);
    assert!((h.events.timeline_position(id) - 0.15).abs() < 1e-8);
    assert_eq!(h.audio.voice_volume(old), Some(0.25));
    assert_eq!(h.audio.voice_pan(old), Some(-1.0));
    assert_eq!(h.audio.voice_state(old), VoiceState::Paused);
    h.events.resume(id).unwrap();
    h.tick();
    let output = h.render(48);
    h.tick();
    assert!(
        output
            .as_chunks::<2>()
            .0
            .iter()
            .all(|frame| frame[0] > frame[1] && frame[1] > 0.0)
    );
    assert!((h.events.timeline_position(id) - 0.151).abs() < 1e-8);
    assert_eq!(h.audio.voice_pool.virtual_count(), 2);
}

#[test]
fn superseded_queued_requests_cancel_after_install_without_touching_unrelated_admissions() {
    for prepare_second in [false, true] {
        let mut h = Harness::with_config(
            AudioConfig {
                virtual_voices: 3,
                ..Default::default()
            },
            16,
        );
        let id = begin(&mut h, cut());
        let old: Vec<_> = h
            .events
            .instance(id)
            .unwrap()
            .voices
            .iter()
            .map(|voice| voice.id)
            .collect();
        h.events.trigger_transition(id, "to-chorus", None).unwrap();
        h.tick();
        h.events.trigger_transition(id, "to-chorus", None).unwrap();
        if prepare_second {
            h.tick();
        }
        assert!(h.events.cancel_transition(id).unwrap());
        h.tick();
        assert_eq!(phase(&h, id), TransitionPhase::Preparing);
        h.render(1);
        let clip = h.clips["short"].get().unwrap();
        let unrelated = h.audio.play(&*clip, &PlayOptions::default()).unwrap();
        h.tick();
        assert_eq!(phase(&h, id), TransitionPhase::Cancelled);
        assert_eq!(h.audio.voice_pool.virtual_count(), 3);
        assert_eq!(
            h.events
                .instance(id)
                .unwrap()
                .voices
                .iter()
                .map(|voice| voice.id)
                .collect::<Vec<_>>(),
            old
        );
        h.render(1);
        h.tick();
        assert_eq!(
            h.audio.voice_monitor(unrelated).unwrap().read().state,
            PlaybackState::Playing
        );
    }
}

#[test]
fn a_committed_fade_wins_even_when_cancellation_was_requested_before_the_game_update() {
    for request_first in [false, true] {
        let mut h = Harness::new(16);
        let id = begin(&mut h, with_transition(false));
        h.events.trigger_transition(id, "to-chorus", None).unwrap();
        h.tick();
        if request_first {
            assert!(h.events.cancel_transition(id).unwrap());
        }
        h.render(24_000 + 1 - 16);
        assert_eq!(phase(&h, id), TransitionPhase::Started);
        assert!(!h.events.cancel_transition(id).unwrap());
        h.tick();
        h.render(256);
        h.tick();
        assert_eq!(phase(&h, id), TransitionPhase::Started);
        assert_eq!(
            h.events
                .transition_status(id)
                .unwrap()
                .unwrap()
                .start_sample,
            Some(24_000)
        );
    }
}

#[test]
fn stealing_a_destination_cancels_it_when_cancellation_cannot_restore_capacity() {
    let mut h = Harness::with_config(
        AudioConfig {
            virtual_voices: 2,
            ..Default::default()
        },
        16,
    );
    let id = begin(&mut h, cut());
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    h.tick();
    h.render(1);
    let clip = h.clips["short"].get().unwrap();
    let unrelated = h
        .audio
        .play(
            &*clip,
            &PlayOptions {
                priority: 255,
                ..Default::default()
            },
        )
        .unwrap();
    assert!(h.events.cancel_transition(id).unwrap());
    h.tick();
    assert_eq!(phase(&h, id), TransitionPhase::Scheduled);
    assert!(
        h.events
            .transition_status(id)
            .unwrap()
            .unwrap()
            .cancellation_requested
    );
    assert_eq!(h.audio.voice_pool.virtual_count(), 2);
    assert!(
        h.audio
            .voice_pool
            .virtual_voices
            .iter()
            .any(|voice| voice.id == unrelated)
    );
    h.render(24_100);
    h.tick();
    assert_eq!(phase(&h, id), TransitionPhase::Cancelled);
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert_eq!(h.audio.voice_pool.virtual_count(), 1);
    assert_eq!(h.audio.voice_state(unrelated), VoiceState::Playing);
    assert!(
        !h.events
            .transition_status(id)
            .unwrap()
            .unwrap()
            .cancellation_requested
    );
}

#[test]
fn a_cancellation_retries_when_voice_capacity_becomes_available() {
    let mut h = Harness::with_config(
        AudioConfig {
            virtual_voices: 2,
            ..Default::default()
        },
        16,
    );
    let id = begin(&mut h, cut());
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    h.tick();
    h.render(1);
    let clip = h.clips["short"].get().unwrap();
    let unrelated = h
        .audio
        .play(
            &*clip,
            &PlayOptions {
                priority: 255,
                ..Default::default()
            },
        )
        .unwrap();
    assert!(h.events.cancel_transition(id).unwrap());
    h.tick();
    assert!(
        h.events
            .transition_status(id)
            .unwrap()
            .unwrap()
            .cancellation_requested
    );
    h.audio.stop(unrelated, Fade::NONE).unwrap();
    h.tick();
    assert_eq!(phase(&h, id), TransitionPhase::Cancelled);
    assert!(
        !h.events
            .transition_status(id)
            .unwrap()
            .unwrap()
            .cancellation_requested
    );
    for value in h.render(256) {
        super::super::layer_seek::level(value, 2.0);
    }
    h.tick();
    assert_eq!(h.audio.voice_pool.virtual_count(), 2);
}

#[test]
fn cancelling_before_the_first_update_does_not_retrigger_an_automatic_rule() {
    let mut h = Harness::new(16);
    h.clip("short", 48_000);
    let mut data = with_transition(false);
    data.timeline.transitions[0].automatic = true;
    let id = h.events.create(Arc::new(data)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    assert!(h.events.cancel_transition(id).unwrap());
    h.tick();
    h.render(256);
    h.tick();
    assert_eq!(phase(&h, id), TransitionPhase::Cancelled);
    assert!(h.events.instance(id).unwrap().transition.is_none());
    assert_eq!(h.events.state(id), EventState::Playing);
}

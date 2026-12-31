use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_device::notices::{AudioMarkerNotice, PendingNotice};
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::TransitionDestination;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::event::transition_status::AudioTransitionPhase;

fn retargetable(layered: bool) -> AudioEventDefinition {
    let mut data = with_transition(layered);
    let first = &mut data.timeline.transitions[0];
    first.source_region = None;
    first.quantization = Quantization::Immediate;
    first.fade = AudioFade::IMMEDIATE;
    let mut next = first.clone();
    next.name = "later".into();
    next.destination = TransitionDestination::Marker {
        name: "intro".into(),
        offset_seconds: 0.0,
    };
    next.quantization = Quantization::NextBeat;
    data.timeline.transitions.push(next);
    data
}

fn markers(h: &mut Harness) -> Vec<(u32, u64)> {
    h.events
        .drain_notices()
        .filter_map(|notice| match notice {
            PendingNotice::Marker(AudioMarkerNotice {
                index: marker,
                dsp_sample,
                ..
            }) => Some((marker, dsp_sample)),
            _ => None,
        })
        .collect()
}

#[test]
fn retargeting_after_rendered_start_keeps_the_intermediate_timeline_and_markers() {
    for layered in [false, true] {
        let mut h = Harness::new(16);
        let id = begin(&mut h, retargetable(layered));
        h.events.trigger_transition(id, "to-chorus", None).unwrap();
        h.tick();
        h.render(128);
        h.events.trigger_transition(id, "later", None).unwrap();
        h.tick();
        assert!(
            (h.events.timeline_position(id) - (0.75 + 128.0 / 48_000.0)).abs() < 1e-8,
            "intermediate timeline (layered={layered}): {}",
            h.events.timeline_position(id)
        );
        assert_eq!(markers(&mut h), [(1, 16), (2, 64)]);
        h.render(48);
        h.tick();
        assert!((h.events.timeline_position(id) - (0.75 + 176.0 / 48_000.0)).abs() < 1e-8);
    }
}

#[test]
fn retargeting_before_the_renderer_decides_preserves_whichever_source_really_started() {
    for layered in [false, true] {
        for started in [false, true] {
            let mut h = Harness::new(16);
            let id = begin(&mut h, retargetable(layered));
            h.events.trigger_transition(id, "to-chorus", None).unwrap();
            h.tick();
            h.events.trigger_transition(id, "later", None).unwrap();
            if started {
                // The renderer wins after the request but before preparation.
                h.render(128);
            }
            h.tick();
            h.render(48);
            h.tick();
            let expected = if started {
                0.75 + 176.0 / 48_000.0
            } else {
                64.0 / 48_000.0
            };
            assert!((h.events.timeline_position(id) - expected).abs() < 1e-8);
            assert_eq!(
                markers(&mut h),
                if started { vec![(1, 16), (2, 64)] } else { Vec::new() }
            );
            h.events.set_volume(id, 0.25).unwrap();
            assert!(h.events.cancel_transition(id).unwrap());
            h.tick();
            let expected_voices = if layered { 2 } else { 1 };
            assert_eq!(h.audio.voice_pool.virtual_count(), expected_voices);
            assert_eq!(
                h.events.transition_status(id).unwrap().unwrap().phase,
                AudioTransitionPhase::Cancelled
            );
            let output = h.render(48);
            h.tick();
            assert!((h.events.timeline_position(id) - expected - 0.001).abs() < 1e-8);
            let level = 0.5 * std::f32::consts::FRAC_1_SQRT_2 * 0.25 * expected_voices as f32;
            assert!(output.iter().all(|value| (*value - level).abs() < 1e-6));
        }
    }
}

#[test]
fn retargeting_a_rendered_future_jump_waits_for_the_output_clock() {
    let mut h = Harness::new(16);
    let mut data = retargetable(true);
    data.timeline.transitions[0].quantization = Quantization::NextBeat;
    let id = begin(&mut h, data);
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    h.tick();
    while let Ok(command) = h.receiver.try_recv() {
        h.engine.apply_command(command).unwrap();
    }
    let mut output = vec![0.0; 24_100 * 2];
    h.engine.render(&mut output, 24_100, 2, 48_000);
    h.events.trigger_transition(id, "later", None).unwrap();
    h.tick();
    assert!((h.events.timeline_position(id) - 16.0 / 48_000.0).abs() < 1e-8);
    assert!(markers(&mut h).is_empty());
    h.engine.advance_clock(24_100);
    h.tick();
    assert!((h.events.timeline_position(id) - (0.75 + 116.0 / 48_000.0)).abs() < 1e-8);
    assert_eq!(markers(&mut h), [(0, 4800), (1, 24_000), (2, 24_048)]);
}

#[test]
fn repeated_requests_coalesce_while_the_renderer_is_stalled() {
    for layered in [false, true] {
        let mut h = Harness::with_config(
            AudioMixerSettings {
                virtual_voices: 2,
                ..Default::default()
            },
            16,
        );
        let id = begin(&mut h, retargetable(layered));
        for _ in 0..128 {
            h.events.trigger_transition(id, "to-chorus", None).unwrap();
            h.tick();
        }
        h.events.trigger_transition(id, "later", None).unwrap();
        h.tick();
        assert_eq!(h.receiver.len(), 2);
        h.render(128);
        h.tick();
        assert!((h.events.timeline_position(id) - (0.75 + 128.0 / 48_000.0)).abs() < 1e-8);
        assert_eq!(markers(&mut h), [(1, 16), (2, 64)]);
        h.render(48);
        assert!(h.events.cancel_transition(id).unwrap());
        h.tick();
        assert_eq!(
            h.events.transition_status(id).unwrap().unwrap().phase,
            AudioTransitionPhase::Cancelled
        );
        assert_eq!(h.audio.voice_pool.virtual_count(), if layered { 2 } else { 1 });
    }
}

#[test]
fn cancelling_an_unprepared_retarget_preserves_a_rendered_future_predecessor() {
    let mut h = Harness::new(16);
    let mut data = retargetable(true);
    data.timeline.transitions[0].quantization = Quantization::NextBeat;
    let id = begin(&mut h, data);
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    h.tick();
    while let Ok(command) = h.receiver.try_recv() {
        h.engine.apply_command(command).unwrap();
    }
    let mut output = vec![0.0; 24_100 * 2];
    h.engine.render(&mut output, 24_100, 2, 48_000);
    h.events.trigger_transition(id, "later", None).unwrap();
    assert!(h.events.cancel_transition(id).unwrap());
    h.tick();
    assert_eq!(
        h.events.transition_status(id).unwrap().unwrap().phase,
        AudioTransitionPhase::Cancelled
    );
    assert!((h.events.timeline_position(id) - 16.0 / 48_000.0).abs() < 1e-8);
    h.engine.advance_clock(24_100);
    h.tick();
    assert!((h.events.timeline_position(id) - (0.75 + 116.0 / 48_000.0)).abs() < 1e-8);
    assert_eq!(markers(&mut h), [(0, 4800), (1, 24_000), (2, 24_048)]);
    assert_eq!(h.audio.voice_pool.virtual_count(), 2);
}

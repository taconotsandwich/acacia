use super::super::{layer_seek::level, layer_stream_seek::delay_replacement};
use super::*;
use acacia_audio_device::AudioEventDefinition;
use acacia_audio_mixer::clock::Quantization;
use acacia_audio_mixer::event::TransitionLatePolicy;

#[test]
fn authored_and_overridden_late_policies_control_whether_the_old_audio_keeps_playing() {
    use TransitionLatePolicy::{KeepDeadline, WaitForReady};
    for (authored, requested, effective) in [
        (WaitForReady, None, WaitForReady),
        (KeepDeadline, None, KeepDeadline),
        (WaitForReady, Some(KeepDeadline), KeepDeadline),
        (KeepDeadline, Some(WaitForReady), WaitForReady),
    ] {
        let mut h = Harness::new(16);
        let mut data = with_transition(true);
        data.timeline.transitions[0].quantization = Quantization::NextTick;
        data.timeline.transitions[0].late_policy = authored;
        let id = begin(&mut h, data);
        h.events
            .trigger_transition(id, "to-chorus", requested)
            .unwrap();
        h.tick();
        let mut producer = delay_replacement(&mut h, id, 1);
        let gate = h
            .events
            .instance(id)
            .unwrap()
            .transition
            .as_ref()
            .unwrap()
            .start
            .clone()
            .unwrap();
        let waiting = h.render(256);
        if effective == WaitForReady {
            for value in waiting {
                level(value, 2.0);
            }
        } else {
            assert!(waiting[0] > 0.0);
            assert!(
                waiting[(50 + 96 - 16) * 2..]
                    .iter()
                    .all(|value| *value == 0.0)
            );
        }
        assert_eq!(gate.sample(), None);
        h.tick();
        let source_end = if effective == WaitForReady {
            272.0
        } else {
            50.0
        };
        assert!((h.events.timeline_position(id) - source_end / 48_000.0).abs() < 1e-8);
        producer.write_interleaved(&[0.5; 1_200]);
        let mut output = [0.0; 384];
        let operations =
            acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
                h.engine.render(&mut output, 192, 2, 48_000);
            });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        let at = 272;
        assert_eq!(gate.sample(), Some(at));
        level(output[191 * 2], 2.0);
        h.engine.advance_clock(192);
        h.engine.drain_reclaims();
        super::musical::marker(&mut h, id, at);
    }
}

#[test]
fn superseding_a_fading_transition_with_an_unready_one_restores_the_original_source() {
    let mut h = Harness::new(16);
    let id = begin(&mut h, with_transition(true));
    h.events.set_timeline_position(id, 0.125).unwrap();
    h.tick();
    h.render(48);
    h.events.set_timeline_position(id, 0.25).unwrap();
    h.tick();
    let mut producer = delay_replacement(&mut h, id, 1);
    let output = h.render(256);
    assert!(output[0] < 0.7);
    for value in &output[96 * 2..] {
        level(*value, 2.0);
    }
    producer.write_interleaved(&[0.5; 1_200]);
    level(h.render(192)[191 * 2], 2.0);
    h.tick();
    assert!((h.events.timeline_position(id) - (0.25 + 96.0 / 48_000.0)).abs() < 1e-8);
}

#[test]
fn transition_policy_roundtrips_in_event_assets_and_defaults_to_waiting() {
    for policy in [
        TransitionLatePolicy::WaitForReady,
        TransitionLatePolicy::KeepDeadline,
    ] {
        let mut data = with_transition(false);
        data.timeline.transitions[0].late_policy = policy;
        let encoded = toml::to_string(&data).unwrap();
        assert_eq!(
            toml::from_str::<AudioEventDefinition>(&encoded).unwrap(),
            data
        );
        let without_policy = encoded
            .lines()
            .filter(|line| !line.starts_with("late_policy = "))
            .collect::<Vec<_>>()
            .join("\n");
        let defaulted: AudioEventDefinition = toml::from_str(&without_policy).unwrap();
        assert_eq!(
            defaulted.timeline.transitions[0].late_policy,
            TransitionLatePolicy::WaitForReady
        );
        assert_eq!(
            AudioEventDefinition::from_value(acacia_binary::to_value(&data).unwrap()).unwrap(),
            data
        );
    }
}

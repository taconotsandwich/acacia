use super::*;
use acacia_audio_clock::BeatClock;
use acacia_audio_clock::Quantization;
use acacia_audio_clock::clock::beat_clock::BeatClockInternal;
use acacia_audio_core::AudioEventId;
use acacia_audio_device::notices::{AudioMarkerNotice, PendingNotice};
use acacia_audio_device::state::internal::AudioStateInternal as _;
use acacia_audio_mixer::event::AudioTransitionLatePolicy;
use acacia_audio_mixer::state::options::AudioPlayOptions;

fn boundary(h: &Harness, id: AudioEventId) -> acacia_audio_clock::AudioScheduledTime {
    h.events
        .instance(id)
        .unwrap()
        .transition
        .as_ref()
        .unwrap()
        .at
        .as_ref()
        .unwrap()
        .clone()
}

pub(super) fn marker(h: &mut Harness, id: AudioEventId, sample: u64) {
    h.tick();
    assert!(h.events.drain_notices().any(|notice| notice
        == PendingNotice::Marker(AudioMarkerNotice {
            event: id,
            index: 1,
            dsp_sample: sample,
        })));
}

#[test]
fn tempo_edits_move_the_transition_fade_and_all_destination_layers() {
    for layered in [false, true] {
        for bpm in [60.0, 240.0] {
            let mut h = Harness::new(16);
            h.clip("short", 96_000);
            h.clip("long", 96_000);
            let id = h.events.create(Arc::new(with_transition(layered))).unwrap();
            h.events.start(id, Quantization::Immediate).unwrap();
            h.tick();
            h.render(16);
            h.tick();
            h.events.trigger_transition(id, "to-chorus", None).unwrap();
            h.tick();
            h.render(32);
            h.beat.set_bpm(bpm).unwrap();
            let at = h.beat.sample_for_beat(1.0);
            let frames = (at - h.beat.clock_sample()) as usize;
            let output = h.render(frames + 128);
            let expected = 0.5 * std::f32::consts::FRAC_1_SQRT_2 * if layered { 2.0 } else { 1.0 };
            assert!(
                output.iter().all(|value| (*value - expected).abs() < 1e-6),
                "layered={layered} bpm={bpm} boundary={at} first mismatch={:?}",
                output
                    .iter()
                    .enumerate()
                    .find(|(_, value)| (**value - expected).abs() >= 1e-6)
            );
            assert_eq!(boundary(&h, id).deadline_sample(), at);
            marker(&mut h, id, at);
        }
    }
}

#[test]
fn starting_the_outgoing_fade_freezes_the_deadline_even_for_a_delayed_tempo_command() {
    for delay_command in [false, true] {
        let mut h = Harness::new(16);
        let id = begin(&mut h, with_transition(true));
        h.events.trigger_transition(id, "to-chorus", None).unwrap();
        h.tick();
        let time = boundary(&h, id);
        h.render(1);
        let delayed = if delay_command {
            h.beat.set_bpm(60.0).unwrap();
            Some(h.receiver.try_recv().unwrap())
        } else {
            None
        };
        h.render((24_000 + 1 - h.beat.clock_sample()) as usize);
        if let Some(command) = delayed {
            h.engine.apply_command(command).unwrap();
        } else {
            h.beat.set_bpm(60.0).unwrap();
        }
        h.render(200);
        assert_eq!(time.deadline_sample(), 24_000);
        marker(&mut h, id, 24_000);
    }
}

#[test]
fn cancellation_before_a_retimed_fade_releases_the_retained_grid() {
    let mut h = Harness::new(16);
    let id = begin(&mut h, with_transition(true));
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    h.tick();
    h.render(32);
    h.beat.set_bpm(60.0).unwrap();
    h.events.stop(id, AudioFade::IMMEDIATE).unwrap();
    h.tick();
    h.render(240);
    assert!(h.render(50_000).iter().all(|value| *value == 0.0));
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
    let points: Vec<_> = (0..4096)
        .map(|index| h.beat.schedule_beat(&h.audio, index as f64).unwrap())
        .collect();
    assert_eq!(points.len(), 4096);
}

#[test]
fn a_seek_before_playback_follows_the_retimed_source_constraint_until_its_fade_commits() {
    let mut h = Harness::new(16);
    h.clip("short", 48_000);
    h.clip("long", 48_000);
    h.render(16);
    let id = h.events.create(Arc::new(super::super::layer_seek::layered())).unwrap();
    h.events.start(id, Quantization::NextBeat).unwrap();
    h.tick();
    h.render(1);
    h.events.set_timeline_position(id, 0.25).unwrap();
    h.tick();
    h.render(1);
    h.beat.set_bpm(60.0).unwrap();
    let at = h.beat.sample_for_beat(1.0);
    let frames = (at - h.beat.clock_sample()) as usize;
    let output = h.render(frames + 128);
    assert!(output[..frames * 2].iter().all(|value| *value == 0.0));
    super::super::layer_seek::level(output[(frames + 127) * 2], 2.0);
    h.tick();
    assert!((h.events.timeline_position(id) - (0.25 + 128.0 / 48_000.0)).abs() < 1e-8);
}

#[test]
fn independent_clock_deadlines_can_change_which_layer_controls_the_group_boundary() {
    let mut h = Harness::new(16);
    h.clip("tone", 48_000);
    let clip = h.clips["tone"].get().unwrap();
    let old = h.audio.play(&clip, &AudioPlayOptions::default()).unwrap();
    h.render(16);
    let mut second = BeatClock::new(h.audio.clock_handle());
    let first_time = h.beat.schedule_beat(&h.audio, 1.0).unwrap();
    let second_time = second.schedule_beat(&h.audio, 0.75).unwrap();
    let layers = [
        (
            &*clip,
            AudioPlayOptions {
                start_at: Some(first_time.clone()),
                ..Default::default()
            },
        ),
        (
            &*clip,
            AudioPlayOptions {
                start_at: Some(second_time.clone()),
                ..Default::default()
            },
        ),
    ];
    let (_, gate) = h
        .audio
        .transition_event_group(
            &[old],
            &layers,
            false,
            false,
            AudioFade::linear(0.002),
            Default::default(),
            AudioTransitionLatePolicy::default(),
            false,
            None,
        )
        .unwrap();
    h.render(16);
    second.set_bpm(60.0).unwrap();
    let at = second.sample_for_beat(0.75);
    assert!(at > first_time.deadline_sample());
    let frames = (at - h.beat.clock_sample()) as usize;
    let mut output = vec![0.0; (frames + 128) * 2];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        while let Ok(command) = h.receiver.try_recv() {
            h.engine.apply_command(command).unwrap();
        }
        h.engine.render(&mut output, frames + 128, 2, 48_000);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(gate.start.sample(), Some(at));
    super::super::layer_seek::level(output[(frames + 127) * 2], 2.0);
    h.engine.advance_clock((frames + 128) as u64);
    h.engine.drain_reclaims();
    h.beat.set_bpm(240.0).unwrap();
    second.set_bpm(240.0).unwrap();
    h.render(1);
    assert_eq!(first_time.deadline_sample(), 24_000);
    assert_eq!(second_time.deadline_sample(), at);
}

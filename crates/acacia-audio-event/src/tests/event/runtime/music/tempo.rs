use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_clock::clock::beat_clock::BeatClockInternal;
use acacia_audio_core::AudioEventId;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::EventTransition;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::Marker;
use acacia_audio_event_model::Region;
use acacia_audio_event_model::TransitionDestination;
use acacia_audio_event_model::tempo::TimelineTempo;
use acacia_audio_mixer::event::AudioTransitionLatePolicy;
use acacia_audio_mixer::event::transition_status::AudioTransitionPhase;

const SEGMENT_FRAMES: usize = 8 * 48_000;

/// One clip with a local grid and a jump to its marker on that grid.
fn segment(tempo: Option<TimelineTempo>, quantization: Quantization) -> AudioEventDefinition {
    let mut definition = definition(Instrument::Single { clip: "segment".into() });
    definition.timeline.tempo = tempo;
    definition.timeline.markers = vec![Marker {
        name: "out".into(),
        position_seconds: 6.0,
    }];
    definition.timeline.transitions = vec![EventTransition {
        name: "jump".into(),
        instrument: None,
        bridge_seconds: None,
        destination: TransitionDestination::Marker {
            name: "out".into(),
            offset_seconds: 0.0,
        },
        source_region: None,
        conditions: Vec::new(),
        automatic: false,
        quantization,
        fade: AudioFade::IMMEDIATE,
        late_policy: AudioTransitionLatePolicy::default(),
    }];
    definition
}

fn local(bpm: f64) -> Option<TimelineTempo> {
    Some(TimelineTempo {
        bpm,
        ..Default::default()
    })
}

fn begin(h: &mut Harness, definition: AudioEventDefinition) -> AudioEventId {
    ramp(h, "segment", SEGMENT_FRAMES);
    let id = h.events.create(Arc::new(definition)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    id
}

fn planned(h: &Harness, id: AudioEventId) -> Option<u64> {
    h.events.transition_status(id).unwrap().unwrap().start_sample
}

/// Where a jump triggered after `lead` frames lands, for one block size.
fn boundary(definition: AudioEventDefinition, lead: usize, block: usize) -> u64 {
    let mut h = Harness::new(256);
    let id = begin(&mut h, definition);
    advance(&mut h, lead, block);
    h.events.trigger_transition(id, "jump", None).unwrap();
    h.tick();
    planned(&h, id).expect("selected boundary")
}

#[test]
fn quantized_transition_lands_on_the_local_beat_sample_at_any_block_size() {
    for block in [64, 480, 1024] {
        let mut h = Harness::new(256);
        let id = begin(&mut h, segment(local(90.0), Quantization::NextBeat));
        // Whole blocks past a tenth of a second, which is before the first beat
        // of the 90 bpm grid at 32000.
        let lead = 9600 / block * block;
        advance(&mut h, lead, block);
        h.events.trigger_transition(id, "jump", None).unwrap();
        h.tick();
        assert_eq!(planned(&h, id), Some(32_000), "block {block}");

        let mut output = Vec::new();
        while h.beat.clock_sample() < 33_000 {
            output.extend(h.render(block));
            h.tick();
        }
        let status = h.events.transition_status(id).unwrap().unwrap();
        assert_eq!(status.phase, AudioTransitionPhase::Started, "block {block}");
        assert_eq!(status.start_sample, Some(32_000), "block {block}");
        // The output resumes at frame `lead`. The ramp runs on until the boundary
        // and takes the destination's value on the very next frame.
        let first_after = (32_000 - lead) * 2;
        assert!(output[first_after - 2] < 0.1, "block {block}");
        assert!(output[first_after] > 0.4, "block {block}");
    }
}

#[test]
fn local_tempo_leaves_other_events_and_the_shared_clock_alone() {
    let mut h = Harness::new(256);
    let bpm = h.beat.bpm();
    let grid = begin(&mut h, segment(local(90.0), Quantization::NextBeat));
    let shared = {
        let id = h
            .events
            .create(Arc::new(segment(None, Quantization::NextBeat)))
            .unwrap();
        h.events.start(id, Quantization::Immediate).unwrap();
        h.tick();
        id
    };
    advance(&mut h, 9600, 64);
    h.events.trigger_transition(grid, "jump", None).unwrap();
    h.events.trigger_transition(shared, "jump", None).unwrap();
    h.tick();
    assert_eq!(planned(&h, grid), Some(32_000));
    assert_eq!(planned(&h, shared), Some(24_000));
    assert_eq!(h.beat.bpm(), bpm);
    assert_eq!(h.beat.quantize(Quantization::NextBeat), 24_000);
}

#[test]
fn local_bars_count_the_local_signature_from_the_offset() {
    let tempo = TimelineTempo {
        bpm: 120.0,
        beats_per_bar: 3,
        beat_unit: 4,
        offset_seconds: 0.25,
    };
    let definition = segment(Some(tempo), Quantization::NextBar);
    for block in [64, 480] {
        // Before the offset the first line is the offset itself.
        assert_eq!(boundary(definition.clone(), 480, block), 12_000, "block {block}");
        // Past it, bars of 1.5 seconds count from the offset.
        assert_eq!(boundary(definition.clone(), 14_400, block), 84_000, "block {block}");
    }
}

#[test]
fn local_grid_wraps_through_the_loop_region() {
    let mut definition = segment(local(80.0), Quantization::NextBeat);
    definition.timeline.loop_region = Some(Region {
        name: "loop".into(),
        start: 0.0,
        end: 1.0,
    });
    for block in [64, 480] {
        // The next line at 0.75 seconds is inside the loop.
        assert_eq!(boundary(definition.clone(), 9600, block), 36_000);
        // At 0.9 seconds no line remains before the loop end. The first one after
        // the wrap sits on the loop start itself, one second in.
        assert_eq!(boundary(definition.clone(), 43_200, block), 48_000);
        // Two passes round, the boundary keeps counting real output samples.
        assert_eq!(boundary(definition.clone(), 91_200, block), 96_000);
    }
}

#[test]
fn local_grid_follows_the_playback_rate_of_the_voice() {
    for block in [64, 480] {
        let mut h = Harness::new(256);
        let id = begin(&mut h, segment(local(120.0), Quantization::NextBeat));
        h.events.set_playback_rate(id, 2.0).unwrap();
        h.tick();
        advance(&mut h, 4800, block);
        h.events.trigger_transition(id, "jump", None).unwrap();
        h.tick();
        // Half a clip second at double speed.
        assert_eq!(planned(&h, id), Some(12_000), "block {block}");
    }
}

#[test]
fn local_grid_follows_the_tempo_of_the_voice() {
    for block in [64, 480] {
        let mut h = Harness::new(256);
        let id = begin(&mut h, segment(local(120.0), Quantization::NextBeat));
        h.events.set_tempo(id, 2.0).unwrap();
        h.tick();
        advance(&mut h, 4800, block);
        h.events.trigger_transition(id, "jump", None).unwrap();
        h.tick();
        // Half a clip second at double tempo, as at double speed.
        assert_eq!(planned(&h, id), Some(12_000), "block {block}");
    }
}

#[test]
fn pausing_defers_the_local_boundary_and_keeps_it_on_the_grid_after_resume() {
    for block in [64, 480] {
        let mut h = Harness::new(256);
        let id = begin(&mut h, segment(local(120.0), Quantization::NextBeat));
        advance(&mut h, 9600, block);
        h.events.pause(id).unwrap();
        h.tick();
        h.events.trigger_transition(id, "jump", None).unwrap();
        advance(&mut h, 24_000, block);
        assert_eq!(planned(&h, id), None, "block {block}");
        h.events.resume(id).unwrap();
        h.tick();
        advance(&mut h, block, block);
        // 0.2 seconds played before the pause, so the beat at half a second is
        // 14400 frames of playback after the 24000 spent paused.
        assert_eq!(planned(&h, id), Some(9600 + 24_000 + 14_400), "block {block}");
    }
}

#[test]
fn a_loop_holding_no_grid_line_rejects_the_jump_and_keeps_playing() {
    let mut definition = segment(local(60.0), Quantization::NextBeat);
    definition.timeline.loop_region = Some(Region {
        name: "loop".into(),
        start: 0.1,
        end: 0.2,
    });
    let mut h = Harness::new(256);
    let id = begin(&mut h, definition);
    advance(&mut h, 9600, 480);
    h.events.trigger_transition(id, "jump", None).unwrap();
    h.tick();
    let status = h.events.transition_status(id).unwrap().unwrap();
    assert_eq!(status.phase, AudioTransitionPhase::Rejected);
    let instance = h.events.instance(id).unwrap();
    assert!(instance.error().unwrap().contains("no grid line"));
    assert_eq!(instance.state, EventState::Sustaining);
    assert!(instance.transition.is_none());
}

#[test]
fn local_grid_lines_match_the_clock_grid_for_the_same_tempo() {
    let tempo = TimelineTempo {
        bpm: 120.0,
        ..Default::default()
    };
    for (quantization, seconds) in [
        (Quantization::NextBeat, 0.5),
        (Quantization::NextBar, 2.0),
        (Quantization::NextEighthNote, 0.25),
        (Quantization::NextDottedQuarterNote, 0.75),
        (Quantization::NextQuarterNoteTriplet, 1.0 / 3.0),
    ] {
        let line = tempo.line_seconds(quantization, 480).unwrap();
        assert!((line - seconds).abs() < 1e-12, "{quantization:?}");
        let next = tempo.next_line_seconds(line * 3.0 + 0.001, quantization, 480);
        assert!((next.unwrap() - line * 4.0).abs() < 1e-9, "{quantization:?}");
        assert_eq!(tempo.next_line_seconds(line, quantization, 480), Some(line));
    }
    assert_eq!(tempo.line_seconds(Quantization::Immediate, 480), None);
    assert_eq!(tempo.next_line_seconds(0.0, Quantization::Immediate, 480), None);
}

use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_clock::clock::beat_clock::BeatClockInternal;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::EventTransition;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::Marker;
use acacia_audio_event_model::Region;
use acacia_audio_event_model::TransitionDestination;
use acacia_audio_event_model::schema::TimelineTempo;
use acacia_audio_event_model::{stinger::MusicSync, tempo::SegmentCues};
use acacia_audio_mixer::event::AudioTransitionLatePolicy;
use acacia_audio_mixer::event::transition_status::AudioTransitionPhase;
use acacia_audio_mixer::event::transition_status::AudioTransitionStatus;

#[path = "jump_bridge.rs"]
mod bridge;
#[path = "jump_chain.rs"]
mod chain;
#[path = "jump_control.rs"]
mod control;

const SECOND: usize = 48_000;

fn jump_to(target: &str, sync: MusicSync, quantization: Quantization) -> EventTransition {
    EventTransition {
        name: "jump".into(),
        instrument: None,
        bridge_seconds: None,
        destination: TransitionDestination::Event {
            event: target.into(),
            marker: None,
            offset_seconds: 0.0,
            sync,
        },
        source_region: None,
        conditions: Vec::new(),
        automatic: false,
        quantization,
        fade: AudioFade::IMMEDIATE,
        late_policy: AudioTransitionLatePolicy::default(),
    }
}

/// A constant source that jumps to the event called `target`.
fn source_to(target: &str, sync: MusicSync, quantization: Quantization) -> AudioEventDefinition {
    let mut data = definition(Instrument::Single { clip: "source".into() });
    data.timeline.transitions = vec![jump_to(target, sync, quantization)];
    data
}

fn destination() -> AudioEventDefinition {
    definition(Instrument::Single {
        clip: "destination".into(),
    })
}

fn load(h: &mut Harness, path: &str, data: AudioEventDefinition) {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, acacia_audio_event_model::AudioEvent::from(data));
    h.definitions.insert(path.into(), handle);
}

fn begin(h: &mut Harness, data: AudioEventDefinition) -> AudioEventId {
    h.clip("source", 8 * SECOND);
    if !h.clips.contains_key("destination") {
        // One second of ramp, so a sample's value is its clip position in seconds.
        ramp(h, "destination", SECOND);
    }
    let id = h.events.create(Arc::new(data)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    id
}

fn status(h: &Harness, id: AudioEventId) -> AudioTransitionStatus {
    h.events.transition_status(id).unwrap().unwrap()
}

fn trigger(h: &mut Harness, id: AudioEventId) {
    h.events.trigger_transition(id, "jump", None).unwrap();
    h.tick();
}

/// Render in blocks up to `sample`, returning what came out.
fn render_to(h: &mut Harness, sample: u64, block: usize) -> Vec<f32> {
    let mut output = Vec::new();
    while h.beat.clock_sample() < sample {
        output.extend(h.render(block));
        h.tick();
    }
    output
}

fn assert_close(actual: f32, expected: f32, what: &str) {
    assert!((actual - expected).abs() < 1.0e-4, "{what}: {actual} is not {expected}");
}

/// The source plays on to `boundary` and the destination's frame `entry` comes
/// out on that sample, whatever blocks rendered it.
fn assert_lands(output: &[f32], lead: usize, boundary: usize, entry: f32, what: &str) {
    let first = (boundary - lead) * 2;
    let gain = output[first - 2] / 0.5;
    assert!(gain > 0.1, "{what}: the source is silent before the boundary");
    assert_close(output[first], gain * entry, what);
    assert_close(output[first + 2], gain * (entry + 1.0 / SECOND as f32), what);
}

#[test]
fn exit_cue_hands_over_on_its_sample_at_any_block_size() {
    for block in [64, 480, 1024] {
        let what = format!("block {block}");
        let mut h = Harness::new(256);
        let mut data = source_to("destination", MusicSync::ExitCue, Quantization::Immediate);
        data.timeline.cues = Some(SegmentCues {
            entry_seconds: 0.0,
            exit_seconds: Some(0.75),
        });
        let mut target = destination();
        target.timeline.cues = Some(SegmentCues {
            entry_seconds: 0.25,
            exit_seconds: None,
        });
        load(&mut h, "destination", target);
        let id = begin(&mut h, data);
        let lead = 9600 / block * block;
        advance(&mut h, lead, block);
        trigger(&mut h, id);
        assert_eq!(status(&h, id).start_sample, Some(36_000), "{what}");

        let output = render_to(&mut h, 37_000, block);
        assert_lands(&output, lead, 36_000, 0.25, &what);
        let settled = status(&h, id);
        assert_eq!(settled.phase, AudioTransitionPhase::Started, "{what}");
        assert_eq!(settled.start_sample, Some(36_000), "{what}");
        assert_eq!(settled.destination_seconds, 0.25, "{what}");
        assert_eq!(h.events.state(id), EventState::Playing, "{what}");
    }
}

#[test]
fn exit_cue_without_an_authored_exit_is_the_end_of_the_clip_or_of_the_loop() {
    let block = 480;
    let mut h = Harness::new(256);
    h.clip("source", SECOND);
    let id = begin_short(
        &mut h,
        source_to("destination", MusicSync::ExitCue, Quantization::Immediate),
    );
    load(&mut h, "destination", destination());
    advance(&mut h, 9600, block);
    trigger(&mut h, id);
    assert_eq!(status(&h, id).start_sample, Some(SECOND as u64));

    let mut h = Harness::new(256);
    let mut data = source_to("destination", MusicSync::ExitCue, Quantization::Immediate);
    data.timeline.loop_region = Some(Region {
        name: "loop".into(),
        start: 0.25,
        end: 0.5,
    });
    load(&mut h, "destination", destination());
    let id = begin(&mut h, data);
    // Past the first pass: the exit is the loop's end on the next one.
    advance(&mut h, 28_800, block);
    trigger(&mut h, id);
    assert_eq!(status(&h, id).start_sample, Some(36_000));
}

/// Keep a clip the test already put in place.
fn begin_short(h: &mut Harness, data: AudioEventDefinition) -> AudioEventId {
    ramp(h, "destination", SECOND);
    let id = h.events.create(Arc::new(data)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    id
}

#[test]
fn missing_destination_reports_and_the_source_keeps_playing() {
    let missing = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&missing);
    acacia_loader::engine::handle_set_missing(&missing);
    for gone in [None, Some(missing)] {
        let mut h = Harness::new(256);
        if let Some(handle) = gone.clone() {
            h.definitions.insert("gone".into(), handle);
        }
        let id = begin(&mut h, source_to("gone", MusicSync::Immediate, Quantization::NextBeat));
        advance(&mut h, 480, 480);
        trigger(&mut h, id);

        assert_eq!(status(&h, id).phase, AudioTransitionPhase::Rejected);
        let error = h.events.instance(id).unwrap().error().unwrap().to_owned();
        assert!(
            error.contains("transition destination 'gone'"),
            "unexpected error: {error}"
        );
        assert_eq!(h.events.state(id), EventState::Playing);
        assert_eq!(h.events.instances.len(), 1);
        let output = render_to(&mut h, 30_000, 480);
        assert!(output.iter().all(|sample| *sample > 0.1));
    }
}

#[test]
fn pending_destination_waits_and_then_takes_the_next_boundary() {
    let mut h = Harness::new(256);
    let pending = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&pending);
    h.definitions.insert("destination".into(), pending.clone());
    let id = begin(
        &mut h,
        source_to("destination", MusicSync::NextBeat, Quantization::Immediate),
    );
    advance(&mut h, 480, 480);
    trigger(&mut h, id);
    assert_eq!(status(&h, id).phase, AudioTransitionPhase::WaitingForData);
    assert_eq!(status(&h, id).start_sample, None);
    assert_eq!(h.events.instances.len(), 1);

    // The first beat passes with the definition still loading.
    let output = render_to(&mut h, 26_400, 480);
    assert!(output.iter().all(|sample| *sample > 0.1));
    assert_eq!(status(&h, id).phase, AudioTransitionPhase::WaitingForData);

    acacia_loader::engine::handle_set_loaded(&pending, destination().into());
    h.tick();
    assert_eq!(status(&h, id).start_sample, Some(48_000));
    let lead = h.beat.clock_sample() as usize;
    let output = render_to(&mut h, 49_000, 480);
    assert_lands(&output, lead, 48_000, 0.0, "pending");
    assert_eq!(status(&h, id).phase, AudioTransitionPhase::Started);
}

#[test]
fn a_named_marker_and_offset_pick_the_entry_and_an_unknown_one_rejects() {
    let marked = |marker: &str| {
        let mut data = source_to("destination", MusicSync::NextBeat, Quantization::Immediate);
        data.timeline.transitions[0].destination = TransitionDestination::Event {
            event: "destination".into(),
            marker: Some(marker.into()),
            offset_seconds: 0.125,
            sync: MusicSync::NextBeat,
        };
        data
    };
    let mut target = destination();
    target.timeline.cues = Some(SegmentCues {
        entry_seconds: 0.75,
        exit_seconds: None,
    });
    target.timeline.markers = vec![Marker {
        name: "in".into(),
        position_seconds: 0.5,
    }];

    let mut h = Harness::new(256);
    load(&mut h, "destination", target.clone());
    let id = begin(&mut h, marked("in"));
    advance(&mut h, 480, 480);
    trigger(&mut h, id);
    let output = render_to(&mut h, 25_000, 480);
    // The marker wins over the entry cue.
    assert_lands(&output, 480, 24_000, 0.625, "marker");

    let mut h = Harness::new(256);
    load(&mut h, "destination", target);
    let id = begin(&mut h, marked("nope"));
    trigger(&mut h, id);
    assert_eq!(status(&h, id).phase, AudioTransitionPhase::Rejected);
    assert!(
        h.events
            .instance(id)
            .unwrap()
            .error()
            .unwrap()
            .contains("no marker named 'nope'")
    );
    assert_eq!(h.events.state(id), EventState::Playing);
    assert_eq!(h.events.instances.len(), 1);
}

#[test]
fn a_destination_without_a_timeline_cannot_be_entered_past_its_start() {
    let mut h = Harness::new(256);
    load(&mut h, "destination", destination());
    let mut target = definition(Instrument::Nested {
        event: "destination".into(),
        parameters: Default::default(),
        inherit_parameters: false,
        inherit_bus: false,
    });
    target.timeline.cues = Some(SegmentCues {
        entry_seconds: 0.5,
        exit_seconds: None,
    });
    load(&mut h, "nested", target);
    let id = begin(
        &mut h,
        source_to("nested", MusicSync::NextBeat, Quantization::Immediate),
    );
    trigger(&mut h, id);
    assert_eq!(status(&h, id).phase, AudioTransitionPhase::Rejected);
    assert_eq!(h.events.state(id), EventState::Playing);
}

#[test]
fn next_cue_and_next_bar_land_on_the_source_timeline_at_any_block_size() {
    for block in [64, 480, 1024] {
        let what = format!("block {block}");
        let mut data = source_to(
            "destination",
            MusicSync::NextCue { name: "out".into() },
            Quantization::Immediate,
        );
        data.timeline.markers = ["out", "other", "out"]
            .iter()
            .zip([0.1, 0.5, 1.5])
            .map(|(name, position_seconds)| Marker {
                name: (*name).into(),
                position_seconds,
            })
            .collect();
        let mut h = Harness::new(256);
        load(&mut h, "destination", destination());
        let id = begin(&mut h, data);
        // Past the first "out", so the second one is next.
        let lead = 9600 / block * block;
        advance(&mut h, lead, block);
        trigger(&mut h, id);
        assert_eq!(status(&h, id).start_sample, Some(72_000), "{what}");
        let output = render_to(&mut h, 73_000, block);
        assert_lands(&output, lead, 72_000, 0.0, &what);

        // A local grid at 90 bpm has its first bar line 4 beats in, not the
        // shared clock's.
        let mut data = source_to("destination", MusicSync::NextBar, Quantization::Immediate);
        data.timeline.tempo = Some(TimelineTempo {
            bpm: 90.0,
            ..Default::default()
        });
        let mut h = Harness::new(256);
        load(&mut h, "destination", destination());
        let id = begin(&mut h, data);
        advance(&mut h, lead, block);
        trigger(&mut h, id);
        assert_eq!(status(&h, id).start_sample, Some(128_000), "{what}");
    }
}

#[test]
fn an_unknown_cue_and_a_cue_outside_the_loop_reject() {
    let mut h = Harness::new(256);
    load(&mut h, "destination", destination());
    let mut data = source_to(
        "destination",
        MusicSync::NextCue { name: "nowhere".into() },
        Quantization::Immediate,
    );
    data.timeline.markers = vec![Marker {
        name: "before".into(),
        position_seconds: 0.1,
    }];
    let id = begin(&mut h, data);
    trigger(&mut h, id);
    assert_eq!(status(&h, id).phase, AudioTransitionPhase::Rejected);
    assert_eq!(h.events.state(id), EventState::Playing);

    let mut h = Harness::new(256);
    load(&mut h, "destination", destination());
    let mut data = source_to("destination", MusicSync::ExitCue, Quantization::Immediate);
    data.timeline.loop_region = Some(Region {
        name: "loop".into(),
        start: 0.0,
        end: 0.5,
    });
    data.timeline.cues = Some(SegmentCues {
        entry_seconds: 0.0,
        exit_seconds: Some(1.0),
    });
    let id = begin(&mut h, data);
    trigger(&mut h, id);
    assert_eq!(status(&h, id).phase, AudioTransitionPhase::Rejected);
    assert_eq!(h.events.state(id), EventState::Playing);
}

/// A source jumping on the first beat to a destination whose clip has not loaded.
fn late(policy: AudioTransitionLatePolicy) -> (Harness, AudioEventId, Handle<AudioClip>) {
    let mut h = Harness::new(256);
    let clip = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&clip);
    h.clips.insert("destination".into(), clip.clone());
    load(&mut h, "destination", destination());
    let mut data = source_to("destination", MusicSync::NextBeat, Quantization::Immediate);
    data.timeline.transitions[0].late_policy = policy;
    let id = begin(&mut h, data);
    advance(&mut h, 480, 480);
    trigger(&mut h, id);
    assert_eq!(status(&h, id).start_sample, Some(24_000));
    (h, id, clip)
}

fn ramp_clip() -> AudioClip {
    AudioClip::buffered(
        (0..SECOND)
            .map(|frame| frame as f32 / SECOND as f32)
            .collect::<Vec<_>>()
            .into(),
        48_000,
        1,
        SECOND as u64,
        1.0,
    )
}

#[test]
fn a_late_destination_moves_the_boundary_while_the_source_plays_on() {
    let (mut h, id, clip) = late(AudioTransitionLatePolicy::WaitForReady);
    let output = render_to(&mut h, 26_400, 480);
    assert!(output.iter().all(|sample| *sample > 0.1));
    assert_ne!(status(&h, id).phase, AudioTransitionPhase::Started);

    acacia_loader::engine::handle_set_loaded(&clip, ramp_clip());
    h.tick();
    assert_eq!(status(&h, id).phase, AudioTransitionPhase::Scheduled);
    assert_eq!(status(&h, id).start_sample, Some(48_000));
    let lead = h.beat.clock_sample() as usize;
    let output = render_to(&mut h, 49_000, 480);
    assert_lands(&output, lead, 48_000, 0.0, "moved");
    assert_eq!(status(&h, id).phase, AudioTransitionPhase::Started);
    assert_eq!(status(&h, id).start_sample, Some(48_000));
}

#[test]
fn a_kept_deadline_stops_the_source_and_starts_the_destination_when_it_can() {
    let (mut h, id, clip) = late(AudioTransitionLatePolicy::KeepDeadline);
    render_to(&mut h, 26_400, 480);
    assert_eq!(status(&h, id).phase, AudioTransitionPhase::Started);
    assert_eq!(status(&h, id).start_sample, Some(24_000));
    let gap = render_to(&mut h, 28_800, 480);
    assert!(gap.iter().all(|sample| *sample == 0.0));

    acacia_loader::engine::handle_set_loaded(&clip, ramp_clip());
    h.tick();
    let output = render_to(&mut h, 33_600, 480);
    assert!(output.iter().any(|sample| *sample > 0.0));
    assert_eq!(h.events.state(id), EventState::Playing);
}

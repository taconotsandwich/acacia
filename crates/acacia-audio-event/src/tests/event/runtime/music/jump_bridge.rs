use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_clock::clock::beat_clock::BeatClockInternal;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::AudioRenderState;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::EventLayer;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::Region;
use acacia_audio_event_model::TransitionDestination;
use acacia_audio_event_model::stinger::MusicSync;
use acacia_audio_event_model::tempo::SegmentCues;
use acacia_audio_mixer::event::AudioTransitionLatePolicy;
use acacia_audio_mixer::event::transition_status::AudioTransitionPhase;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;

const PAN: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// One frame of a one second ramp at half volume is about 7e-6, so this tells
/// neighbouring frames apart.
fn exact(actual: f32, mono: f32, what: &str) {
    let expected = mono * PAN;
    assert!((actual - expected).abs() < 2.0e-6, "{what}: {actual} is not {expected}");
}

/// A source that leaves at its exit cue, sample 36 000, through a half volume
/// instrument.
fn through_instrument(bridge: Option<f64>) -> AudioEventDefinition {
    let mut data = source_to("destination", MusicSync::ExitCue, Quantization::Immediate);
    data.timeline.cues = Some(SegmentCues {
        entry_seconds: 0.0,
        exit_seconds: Some(0.75),
    });
    let jump = &mut data.timeline.transitions[0];
    jump.instrument = Some(EventLayer {
        clip: "sting".into(),
        volume: 0.5,
        playback_rate: 1.0,
        ..Default::default()
    });
    jump.bridge_seconds = bridge;
    data
}

fn settle(h: &mut Harness) {
    h.tick();
    h.render(480);
    h.tick();
    h.tick();
}

fn set_paused(h: &mut Harness, id: AudioEventId, bus: bool, paused: bool) {
    if bus {
        let master = h.mixer.find_bus("Master").unwrap();
        h.mixer.set_bus_paused(master, paused).unwrap();
    } else if paused {
        h.events.pause(id).unwrap();
    } else {
        h.events.resume(id).unwrap();
    }
}

#[test]
fn a_bridge_plays_the_instrument_from_the_exit_cue_up_to_the_destination() {
    for block in [64, 480, 1024] {
        let what = format!("block {block}");
        let mut h = Harness::new(256);
        ramp(&mut h, "sting", SECOND);
        let mut target = destination();
        target.timeline.cues = Some(SegmentCues {
            entry_seconds: 0.25,
            exit_seconds: None,
        });
        load(&mut h, "destination", target);
        let id = begin(&mut h, through_instrument(Some(0.25)));
        let lead = 9600 / block * block;
        advance(&mut h, lead, block);
        trigger(&mut h, id);
        assert_eq!(status(&h, id).start_sample, Some(48_000), "{what}");
        assert_eq!(status(&h, id).phase, AudioTransitionPhase::Scheduled, "{what}");

        let output = render_to(&mut h, 49_000, block);
        let frame = |sample: usize| output[(sample - lead) * 2];
        exact(frame(35_999), 0.5, &what);
        exact(frame(36_000), 0.0, &what);
        exact(frame(36_001), 0.5 / 48_000.0, &what);
        exact(frame(42_000), 0.5 * 6_000.0 / 48_000.0, &what);
        exact(frame(47_999), 0.5 * 11_999.0 / 48_000.0, &what);
        exact(frame(48_000), 0.25, &what);
        exact(frame(48_001), 0.25 + 1.0 / 48_000.0, &what);
        let settled = status(&h, id);
        assert_eq!(settled.phase, AudioTransitionPhase::Started, "{what}");
        assert_eq!(settled.start_sample, Some(48_000), "{what}");
        assert_eq!(settled.destination_seconds, 0.25, "{what}");
        assert_eq!(h.events.state(id), EventState::Playing, "{what}");
        h.tick();
        let source = h.events.instance(id).unwrap();
        assert!(source.retiring.is_empty(), "{what}: the bridge is over");
    }
}

#[test]
fn an_instrument_without_a_bridge_sounds_beside_the_destination_and_retires() {
    for block in [64, 480, 1024] {
        let what = format!("block {block}");
        let mut h = Harness::new(256);
        ramp(&mut h, "sting", 6_000);
        load(&mut h, "destination", destination());
        let id = begin(&mut h, through_instrument(None));
        let lead = 9600 / block * block;
        advance(&mut h, lead, block);
        trigger(&mut h, id);
        assert_eq!(status(&h, id).start_sample, Some(36_000), "{what}");
        let monitor = h
            .events
            .instance(id)
            .unwrap()
            .transition
            .as_ref()
            .unwrap()
            .instrument_voice
            .as_ref()
            .unwrap()
            .monitor
            .clone();

        let mut output = render_to(&mut h, 37_000, block);
        assert_eq!(status(&h, id).phase, AudioTransitionPhase::Started, "{what}");
        assert_eq!(status(&h, id).start_sample, Some(36_000), "{what}");
        assert_eq!(
            h.events.instance(id).unwrap().retiring.len(),
            1,
            "{what}: the instrument is the tail of the shell"
        );
        output.extend(render_to(&mut h, 44_000, block));
        let frame = |sample: usize| output[(sample - lead) * 2];
        let both = |position: f32| position / 48_000.0 + 0.5 * position / 6_000.0;
        exact(frame(35_999), 0.5, &what);
        exact(frame(36_000), 0.0, &what);
        exact(frame(36_001), both(1.0), &what);
        exact(frame(41_999), both(5_999.0), &what);
        exact(frame(42_000), 6_000.0 / 48_000.0, &what);
        assert_eq!(monitor.read().state, AudioRenderState::Finished, "{what}");
        h.tick();
        assert!(h.events.instance(id).unwrap().retiring.is_empty(), "{what}");

        render_to(&mut h, 36_000 + SECOND as u64 + 2_000, block);
        settle(&mut h);
        assert_eq!(h.events.state(id), EventState::Stopped, "{what}");
        assert_eq!(h.events.instances.len(), 1, "{what}");
    }
}

#[test]
fn a_pause_holds_what_is_left_of_the_bridge() {
    let block = 480;
    // (pause, resume, the destination's start). A pause inside the bridge adds
    // its length. One that outlasts the departure sends the instrument off from
    // the resume. One that ends before the departure moves nothing.
    let cases = [
        (40_320, 60_000, 67_680),
        (19_200, 60_000, 72_000),
        (19_200, 28_800, 48_000),
    ];
    for bus in [false, true] {
        for (pause, resume, landing) in cases {
            let what = format!("bus {bus}, pause {pause} to {resume}");
            let mut h = Harness::new(256);
            ramp(&mut h, "sting", SECOND);
            load(&mut h, "destination", destination());
            let id = begin(&mut h, through_instrument(Some(0.25)));
            advance(&mut h, 480, block);
            trigger(&mut h, id);
            let before = render_to(&mut h, pause, block);
            set_paused(&mut h, id, bus, true);
            h.tick();
            let silent = render_to(&mut h, resume, block);
            assert!(silent.iter().all(|sample| *sample == 0.0), "{what}");
            assert_ne!(status(&h, id).phase, AudioTransitionPhase::Started, "{what}");

            set_paused(&mut h, id, bus, false);
            h.tick();
            assert_eq!(status(&h, id).start_sample, Some(landing), "{what}");
            let output = render_to(&mut h, landing + 1_000, block);
            let frame = |sample: u64| output[(sample - resume) as usize * 2];
            let departure = landing - 12_000;
            if departure > resume {
                exact(frame(departure - 1), 0.5, &what);
            } else if pause > 36_000 {
                exact(before[before.len() - 2], 0.5 * 4_319.0 / 48_000.0, &what);
            }
            exact(frame(landing - 1), 0.5 * 11_999.0 / 48_000.0, &what);
            exact(frame(landing), 0.0, &what);
            exact(frame(landing + 1), 1.0 / 48_000.0, &what);
            assert_eq!(status(&h, id).phase, AudioTransitionPhase::Started, "{what}");
            assert_eq!(status(&h, id).start_sample, Some(landing), "{what}");
            h.tick();
            assert!(h.events.instance(id).unwrap().retiring.is_empty(), "{what}");
        }
    }
}

#[test]
fn a_pause_after_the_bridge_has_played_leaves_the_destination_to_take_over() {
    for bus in [false, true] {
        let what = format!("bus {bus}");
        let mut h = Harness::new(256);
        ramp(&mut h, "sting", SECOND);
        load(&mut h, "destination", destination());
        let id = begin(&mut h, through_instrument(Some(0.25)));
        advance(&mut h, 480, 480);
        trigger(&mut h, id);
        assert_eq!(status(&h, id).start_sample, Some(48_000), "{what}");
        // The bridge plays out with no update in between, so the pause is the
        // first thing the event sees after its destination's sample.
        h.render(48_000);
        set_paused(&mut h, id, bus, true);
        h.tick();
        assert_eq!(status(&h, id).phase, AudioTransitionPhase::Started, "{what}");
        assert_eq!(status(&h, id).start_sample, Some(48_000), "{what}");
        let destination = h.events.child(id).unwrap().expect("the destination took over");
        assert_eq!(h.events.state(destination), EventState::Playing, "{what}");
    }
}

#[test]
fn stopping_during_the_bridge_leaves_nothing_behind() {
    // Before the departure, and with the instrument sounding.
    for stop_at in [9_600, 40_320] {
        let mut h = Harness::new(256);
        ramp(&mut h, "sting", SECOND);
        load(&mut h, "destination", destination());
        let id = begin(&mut h, through_instrument(Some(0.25)));
        advance(&mut h, 480, 480);
        trigger(&mut h, id);
        let monitor = h
            .events
            .instance(id)
            .unwrap()
            .transition
            .as_ref()
            .unwrap()
            .instrument_voice
            .as_ref()
            .unwrap()
            .monitor
            .clone();
        render_to(&mut h, stop_at, 480);
        h.events.stop(id, AudioFade::IMMEDIATE).unwrap();
        settle(&mut h);
        assert_eq!(h.events.state(id), EventState::Stopped, "{stop_at}");
        assert_eq!(h.events.instances.len(), 1, "{stop_at}");
        assert!(monitor.read().state.is_terminal(), "{stop_at}");
        let output = render_to(&mut h, 60_000, 480);
        assert!(output.iter().all(|sample| *sample == 0.0), "{stop_at}");
    }
}

#[test]
fn a_missing_instrument_refuses_the_transition_with_the_source_playing() {
    let missing = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&missing);
    acacia_loader::engine::handle_set_missing(&missing);
    let mut h = Harness::new(256);
    h.clips.insert("sting".into(), missing);
    load(&mut h, "destination", destination());
    let id = begin(&mut h, through_instrument(Some(0.25)));
    advance(&mut h, 480, 480);
    trigger(&mut h, id);

    assert_eq!(status(&h, id).phase, AudioTransitionPhase::Rejected);
    let error = h.events.instance(id).unwrap().error().unwrap().to_owned();
    assert!(
        error.contains("transition instrument clip is unavailable"),
        "unexpected error: {error}"
    );
    assert_eq!(h.events.instances.len(), 1);
    let output = render_to(&mut h, 60_000, 480);
    assert!(output.iter().all(|sample| *sample > 0.1));
}

#[test]
fn a_loading_instrument_holds_the_transition_until_it_can_sound() {
    let mut h = Harness::new(256);
    let sting = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&sting);
    h.clips.insert("sting".into(), sting.clone());
    load(&mut h, "destination", destination());
    let id = begin(&mut h, through_instrument(Some(0.25)));
    advance(&mut h, 480, 480);
    trigger(&mut h, id);
    assert_eq!(status(&h, id).phase, AudioTransitionPhase::WaitingForData);
    assert_eq!(h.events.instances.len(), 1, "nothing is scheduled yet");
    render_to(&mut h, 9_600, 480);
    assert_eq!(status(&h, id).phase, AudioTransitionPhase::WaitingForData);

    acacia_loader::engine::handle_set_loaded(&sting, ramp_clip());
    h.tick();
    assert_eq!(status(&h, id).phase, AudioTransitionPhase::Scheduled);
    assert_eq!(status(&h, id).start_sample, Some(48_000));
    let lead = h.beat.clock_sample();
    let output = render_to(&mut h, 49_000, 480);
    let frame = |sample: u64| output[(sample - lead) as usize * 2];
    exact(frame(35_999), 0.5, "loaded");
    exact(frame(47_999), 0.5 * 11_999.0 / 48_000.0, "loaded");
    exact(frame(48_000), 0.0, "loaded");

    // Until then it can still be called off.
    let mut h = Harness::new(256);
    let sting = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&sting);
    h.clips.insert("sting".into(), sting);
    load(&mut h, "destination", destination());
    let id = begin(&mut h, through_instrument(Some(0.25)));
    advance(&mut h, 480, 480);
    trigger(&mut h, id);
    assert!(h.events.cancel_transition(id).unwrap());
    h.tick();
    assert_eq!(status(&h, id).phase, AudioTransitionPhase::Cancelled);
    let output = render_to(&mut h, 60_000, 480);
    assert!(output.iter().all(|sample| *sample > 0.1));
}

#[test]
fn a_late_destination_moves_the_bridge_with_the_boundary() {
    let (mut h, id, clip) = late_bridge(AudioTransitionLatePolicy::WaitForReady);
    let output = render_to(&mut h, 26_400, 480);
    assert!(output.iter().all(|sample| *sample > 0.1));
    assert_ne!(status(&h, id).phase, AudioTransitionPhase::Scheduled);

    acacia_loader::engine::handle_set_loaded(&clip, ramp_clip());
    h.tick();
    assert_eq!(status(&h, id).phase, AudioTransitionPhase::Scheduled);
    assert_eq!(status(&h, id).start_sample, Some(60_000));
    let lead = h.beat.clock_sample();
    let output = render_to(&mut h, 61_000, 480);
    let frame = |sample: u64| output[(sample - lead) as usize * 2];
    exact(frame(47_999), 0.5, "moved");
    exact(frame(48_000), 0.0, "moved");
    exact(frame(59_999), 0.5 * 11_999.0 / 48_000.0, "moved");
    exact(frame(60_000), 0.0, "moved");
    assert_eq!(status(&h, id).start_sample, Some(60_000));
}

#[test]
fn a_kept_deadline_departs_on_time_and_the_destination_keeps_the_bridge() {
    let (mut h, id, clip) = late_bridge(AudioTransitionLatePolicy::KeepDeadline);
    let lead = h.beat.clock_sample();
    let mut output = render_to(&mut h, 26_400, 480);
    assert_eq!(status(&h, id).phase, AudioTransitionPhase::Scheduled);
    acacia_loader::engine::handle_set_loaded(&clip, ramp_clip());
    h.tick();
    output.extend(render_to(&mut h, 37_000, 480));
    let frame = |sample: u64| output[(sample - lead) as usize * 2];
    exact(frame(23_999), 0.5, "kept");
    exact(frame(24_000), 0.0, "kept");
    exact(frame(35_999), 0.5 * 11_999.0 / 48_000.0, "kept");
    exact(frame(36_000), 0.0, "kept");
    exact(frame(36_001), 1.0 / 48_000.0, "kept");
    assert_eq!(status(&h, id).phase, AudioTransitionPhase::Started);
    assert_eq!(status(&h, id).start_sample, Some(36_000));
}

/// A bridged jump on the first beat to a destination whose clip has not loaded.
fn late_bridge(policy: AudioTransitionLatePolicy) -> (Harness, AudioEventId, Handle<AudioClip>) {
    let mut h = Harness::new(256);
    let clip = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&clip);
    h.clips.insert("destination".into(), clip.clone());
    ramp(&mut h, "sting", SECOND);
    load(&mut h, "destination", destination());
    let mut data = through_instrument(Some(0.25));
    data.timeline.cues = None;
    let jump = &mut data.timeline.transitions[0];
    jump.late_policy = policy;
    jump.destination = TransitionDestination::Event {
        event: "destination".into(),
        marker: None,
        offset_seconds: 0.0,
        sync: MusicSync::NextBeat,
    };
    let id = begin(&mut h, data);
    advance(&mut h, 480, 480);
    trigger(&mut h, id);
    assert_eq!(status(&h, id).start_sample, Some(36_000));
    (h, id, clip)
}

#[test]
fn the_tail_follows_the_event_after_the_hand_over() {
    let mut h = Harness::new(256);
    h.clip("sting", 4 * SECOND);
    h.clip("destination", 8 * SECOND);
    load(&mut h, "destination", destination());
    let id = begin(&mut h, through_instrument(None));
    advance(&mut h, 480, 480);
    trigger(&mut h, id);
    render_to(&mut h, 37_000, 480);
    let frames = h.render(480);
    h.tick();
    // Both clips hold 0.5, and the instrument plays at half volume.
    exact(frames[0], 0.75, "together");

    h.events.set_volume(id, 0.5).unwrap();
    h.tick();
    h.render(480);
    h.tick();
    exact(h.render(480)[0], 0.375, "both follow the volume");

    h.events.pause(id).unwrap();
    h.tick();
    h.render(480);
    h.tick();
    assert!(h.render(480).iter().all(|sample| *sample == 0.0));
    h.events.resume(id).unwrap();
    h.tick();
    h.render(480);
    h.tick();
    exact(h.render(480)[0], 0.375, "both resume");

    h.events.stop(id, AudioFade::IMMEDIATE).unwrap();
    settle(&mut h);
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert_eq!(h.events.instances.len(), 1);
    assert!(h.render(480).iter().all(|sample| *sample == 0.0));
}

#[test]
fn an_instrument_never_inherits_the_loop_of_its_event() {
    let mut h = Harness::new(256);
    ramp(&mut h, "sting", 6_000);
    h.clip("destination", 8 * SECOND);
    load(&mut h, "destination", destination());
    let mut data = through_instrument(None);
    data.timeline.loop_region = Some(Region {
        name: "loop".into(),
        start: 0.0,
        end: 1.0,
    });
    let id = begin(&mut h, data);
    advance(&mut h, 480, 480);
    trigger(&mut h, id);
    render_to(&mut h, 44_000, 480);
    let output = h.render(480);
    exact(output[0], 0.5, "the instrument has gone, not looped");
    h.tick();
    assert!(h.events.instance(id).unwrap().retiring.is_empty());
}

/// A source on its own timeline, and one whose timeline follows its output. The
/// destination ends at 48 000 and the instrument at 84 000.
fn tail_outlasting_the_destination() -> [(Harness, AudioEventId); 2] {
    let layered = Instrument::Layered {
        layers: vec![EventLayer {
            clip: "source".into(),
            volume: 1.0,
            playback_rate: 1.0,
            ..Default::default()
        }],
    };
    let single = through_instrument(None).instrument;
    [single, layered].map(|instrument| {
        let mut h = Harness::new(256);
        h.clip("sting", SECOND);
        h.clip("destination", SECOND / 4);
        load(&mut h, "destination", destination());
        let mut data = through_instrument(None);
        data.instrument = instrument;
        let id = begin(&mut h, data);
        advance(&mut h, 480, 480);
        trigger(&mut h, id);
        render_to(&mut h, 60_000, 480);
        (h, id)
    })
}

#[test]
fn a_source_ends_after_a_tail_that_outlasts_the_destination() {
    for (mut h, id) in tail_outlasting_the_destination() {
        assert_eq!(h.events.state(id), EventState::Playing);
        exact(h.render(480)[0], 0.25, "the tail alone");
        render_to(&mut h, 85_000, 480);
        settle(&mut h);
        assert_eq!(h.events.state(id), EventState::Stopped);
        assert_eq!(h.events.instances.len(), 1);
    }
}

#[test]
fn a_tail_outlasting_the_destination_follows_the_event_and_stops_with_it() {
    for (mut h, id) in tail_outlasting_the_destination() {
        h.events.set_volume(id, 0.5).unwrap();
        h.tick();
        h.render(480);
        h.tick();
        exact(h.render(480)[0], 0.125, "the tail follows the volume");

        h.events.stop(id, AudioFade::IMMEDIATE).unwrap();
        settle(&mut h);
        assert_eq!(h.events.state(id), EventState::Stopped);
        assert_eq!(h.events.instances.len(), 1);
        assert!(h.render(480).iter().all(|sample| *sample == 0.0));
    }
}

#[test]
fn a_tail_outlasting_the_destination_follows_the_event_s_transposition() {
    let [(mut h, id), _] = tail_outlasting_the_destination();
    let tail = h.events.instance(id).unwrap().retiring[0].id;

    h.events.set_transpose_semitones(id, 7.0).unwrap();
    h.tick();

    assert_eq!(h.audio.time_stretch(tail).unwrap().transpose_semitones, 7.0);
}

#[test]
fn the_tail_of_an_earlier_hop_follows_the_chain_and_stops_with_it() {
    let mut h = Harness::new(256);
    h.clip("sting", 8 * SECOND);
    h.clip("next", 8 * SECOND);
    h.clip("last", 8 * SECOND);
    let hop_to = |clip: &str, target: &str, instrument: bool| {
        let mut data = definition(Instrument::Single { clip: clip.into() });
        let mut jump = jump_to(target, MusicSync::NextBeat, Quantization::Immediate);
        jump.instrument = instrument.then(|| EventLayer {
            clip: "sting".into(),
            volume: 0.5,
            playback_rate: 1.0,
            ..Default::default()
        });
        data.timeline.transitions = vec![jump];
        data
    };
    load(&mut h, "next", hop_to("next", "last", true));
    load(&mut h, "last", definition(Instrument::Single { clip: "last".into() }));
    let id = begin(&mut h, hop_to("source", "next", false));
    advance(&mut h, 480, 480);
    trigger(&mut h, id);
    let hop = status(&h, id).start_sample.unwrap();
    render_to(&mut h, hop + 480, 480);
    trigger(&mut h, id);
    let boundary = status(&h, id).start_sample.unwrap();
    render_to(&mut h, boundary + 960, 480);
    assert_eq!(status(&h, id).phase, AudioTransitionPhase::Started);
    assert_eq!(h.events.instances.len(), 3, "owner, tail and destination");
    exact(h.render(480)[0], 0.75, "the destination and the tail");
    h.tick();

    h.events.set_volume(id, 0.5).unwrap();
    h.tick();
    h.tick();
    h.render(480);
    h.tick();
    exact(h.render(480)[0], 0.375, "the owner's volume reaches the tail");

    h.events.pause(id).unwrap();
    h.tick();
    h.tick();
    h.render(480);
    h.tick();
    assert!(h.render(480).iter().all(|sample| *sample == 0.0));
    h.events.resume(id).unwrap();
    h.tick();
    h.tick();
    h.render(480);
    h.tick();
    exact(h.render(480)[0], 0.375, "the owner's resume reaches the tail");

    h.events.stop(id, AudioFade::IMMEDIATE).unwrap();
    settle(&mut h);
    settle(&mut h);
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert_eq!(h.events.instances.len(), 1);
    assert!(h.render(480).iter().all(|sample| *sample == 0.0));
}

#[test]
fn rendering_the_departure_and_the_arrival_allocates_nothing() {
    let mut h = Harness::new(256);
    ramp(&mut h, "sting", SECOND);
    load(&mut h, "destination", destination());
    let id = begin(&mut h, through_instrument(Some(0.25)));
    advance(&mut h, 480, 480);
    trigger(&mut h, id);
    for boundary in [36_000, 48_000] {
        render_to(&mut h, boundary - 480, 480);
        h.render(480 - 16);
        let mut output = [0.0; 128];
        let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            h.engine.render(&mut output, 64, 2, 48_000);
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0), "{boundary}");
        h.engine.advance_clock(64);
        h.tick();
    }
}

use super::*;

/// A source that hands over at bar 1 with its destination held, past the point
/// where the hold has started.
fn held(block: usize) -> (Harness, AudioEventId) {
    let mut h = Harness::new(256);
    load(&mut h, "destination", destination());
    let id = begin(
        &mut h,
        source_to("destination", MusicSync::NextBar, Quantization::Immediate),
    );
    advance(&mut h, block, block);
    trigger(&mut h, id);
    assert_eq!(status(&h, id).start_sample, Some(96_000));
    assert_eq!(h.events.instances.len(), 2);
    (h, id)
}

/// The same with a destination that is not ready, so the source stop is not sent.
fn not_ready() -> (Harness, AudioEventId) {
    let mut h = Harness::new(256);
    let clip = Handle::new(AssetId::new());
    clip.set_loading();
    h.clips.insert("destination".into(), clip);
    load(&mut h, "destination", destination());
    let id = begin(
        &mut h,
        source_to("destination", MusicSync::NextBar, Quantization::Immediate),
    );
    advance(&mut h, 480, 480);
    trigger(&mut h, id);
    assert_eq!(status(&h, id).start_sample, Some(96_000));
    assert_eq!(h.events.instances.len(), 2);
    (h, id)
}

fn settle(h: &mut Harness) {
    h.tick();
    h.render(480);
    h.tick();
    h.tick();
}

#[test]
fn stopping_the_source_during_the_hold_takes_the_destination_with_it() {
    let (mut h, id) = held(480);
    h.events.stop(id, Fade::NONE).unwrap();
    settle(&mut h);
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert_eq!(h.events.instances.len(), 1);
    let output = render_to(&mut h, 100_000, 480);
    assert!(output.iter().all(|sample| *sample == 0.0));
}

#[test]
fn cancelling_before_the_source_stop_is_sent_leaves_it_playing() {
    let (mut h, id) = not_ready();
    assert!(h.events.cancel_transition(id).unwrap());
    h.tick();
    assert_eq!(status(&h, id).phase, TransitionPhase::Cancelled);
    settle(&mut h);
    assert_eq!(h.events.instances.len(), 1);
    assert_eq!(h.events.state(id), EventState::Playing);
    let output = render_to(&mut h, 100_000, 480);
    assert!(output.iter().all(|sample| *sample > 0.1));
}

#[test]
fn a_scheduled_source_stop_cannot_be_cancelled_or_superseded() {
    let (mut h, id) = held(480);
    assert_eq!(status(&h, id).phase, TransitionPhase::Scheduled);
    assert!(!h.events.cancel_transition(id).unwrap());
    assert!(h.events.trigger_transition(id, "jump", None).is_err());
    let lead = h.beat.clock_sample() as usize;
    let output = render_to(&mut h, 97_000, 480);
    assert_lands(&output, lead, 96_000, 0.0, "not cancelled");
    assert_eq!(status(&h, id).phase, TransitionPhase::Started);
}

#[test]
fn a_new_request_replaces_a_destination_still_waiting() {
    let mut h = Harness::new(256);
    let clip = Handle::new(AssetId::new());
    clip.set_loading();
    h.clips.insert("destination".into(), clip);
    ramp(&mut h, "other", SECOND);
    load(&mut h, "destination", destination());
    load(
        &mut h,
        "other",
        definition(Instrument::Single {
            clip: "other".into(),
        }),
    );
    let mut data = source_to("destination", MusicSync::NextBar, Quantization::Immediate);
    let mut second = jump_to("other", MusicSync::NextBeat, Quantization::Immediate);
    second.name = "second".into();
    data.timeline.transitions.push(second);
    let id = begin(&mut h, data);
    advance(&mut h, 480, 480);
    trigger(&mut h, id);
    assert_eq!(status(&h, id).start_sample, Some(96_000));

    h.events.trigger_transition(id, "second", None).unwrap();
    h.tick();
    assert_eq!(status(&h, id).start_sample, Some(24_000));
    let output = render_to(&mut h, 25_000, 480);
    assert_lands(&output, 480, 24_000, 0.0, "second");
    settle(&mut h);
    assert_eq!(h.events.instances.len(), 2);
}

#[test]
fn the_source_id_controls_the_whole_chain() {
    let block = 480;
    let (mut h, id) = held(block);
    let lead = h.beat.clock_sample() as usize;
    let output = render_to(&mut h, 97_920, block);
    assert_lands(&output, lead, 96_000, 0.0, "landed");
    assert!(h.events.child(id).unwrap().is_some());

    // A held ramp: compare with the same frames at half the level.
    let level = h.render(block)[0];
    h.events.set_volume(id, 0.5).unwrap();
    h.tick();
    h.render(block);
    let frames = h.render(block);
    let expected = (level + 2.0 * block as f32 * (level / (1920.0 + 480.0))) * 0.5;
    assert!(
        (frames[0] - expected).abs() < 0.02,
        "{} {expected}",
        frames[0]
    );

    h.events.pause(id).unwrap();
    h.tick();
    h.render(block);
    h.tick();
    assert!(h.render(block).iter().all(|sample| *sample == 0.0));
    h.events.resume(id).unwrap();
    h.tick();
    h.render(block);
    assert!(h.render(block).iter().any(|sample| *sample > 0.0));

    h.events.stop(id, Fade::NONE).unwrap();
    settle(&mut h);
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert_eq!(h.events.instances.len(), 1);
    assert!(h.render(block).iter().all(|sample| *sample == 0.0));
}

#[test]
fn the_chain_ends_with_its_last_destination() {
    let (mut h, id) = held(480);
    render_to(&mut h, 96_000 + 2 * SECOND as u64, 480);
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert_eq!(h.events.instances.len(), 1);
}

#[test]
fn a_layered_source_hands_over_at_the_same_sample() {
    for block in [64, 480] {
        let what = format!("block {block}");
        let mut h = Harness::new(256);
        load(&mut h, "destination", destination());
        let mut data = source_to("destination", MusicSync::NextBeat, Quantization::Immediate);
        data.instrument = Instrument::Layered {
            layers: vec![EventLayer {
                clip: "source".into(),
                volume: 1.0,
                playback_rate: 1.0,
                ..Default::default()
            }],
        };
        let id = begin(&mut h, data);
        let lead = 9600 / block * block;
        advance(&mut h, lead, block);
        trigger(&mut h, id);
        assert_eq!(status(&h, id).start_sample, Some(24_000), "{what}");
        let output = render_to(&mut h, 25_000, block);
        assert_lands(&output, lead, 24_000, 0.0, &what);
        assert_eq!(status(&h, id).phase, TransitionPhase::Started, "{what}");
        assert_eq!(h.events.state(id), EventState::Playing, "{what}");
    }
}

#[test]
fn an_automatic_rule_reaches_the_destination() {
    let mut h = Harness::new(256);
    load(&mut h, "destination", destination());
    let mut data = source_to("destination", MusicSync::NextBeat, Quantization::Immediate);
    data.timeline.regions = vec![Region {
        name: "late".into(),
        start: 0.1,
        end: 1.0,
    }];
    data.timeline.transitions[0].source_region = Some("late".into());
    data.timeline.transitions[0].automatic = true;
    let id = begin(&mut h, data);
    advance(&mut h, 9600, 480);
    assert_eq!(status(&h, id).start_sample, Some(24_000));
    let lead = h.beat.clock_sample() as usize;
    let output = render_to(&mut h, 25_000, 480);
    assert_lands(&output, lead, 24_000, 0.0, "automatic");
}

#[test]
fn instrument_and_bridge_on_an_event_destination_stay_refused_by_name() {
    let mut h = Harness::new(256);
    let mut instrument = source_to("destination", MusicSync::NextBeat, Quantization::Immediate);
    instrument.timeline.transitions[0].instrument = Some(EventLayer {
        clip: "source".into(),
        volume: 1.0,
        playback_rate: 1.0,
        ..Default::default()
    });
    let mut bridge = instrument.clone();
    bridge.timeline.transitions[0].bridge_seconds = Some(1.0);
    for (data, name) in [
        (instrument, "event transition instrument"),
        (bridge, "event transition bridge"),
    ] {
        let error = h.events.create(Arc::new(data)).unwrap_err().to_string();
        assert!(error.contains(name), "{error}");
        assert!(error.contains("not supported"), "{error}");
    }
}

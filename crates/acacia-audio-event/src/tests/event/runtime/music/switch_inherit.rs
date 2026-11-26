use super::*;
use acacia_audio_clock::clock::beat_clock::BeatClockInternal;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::stinger::MusicSync;
use acacia_audio_mixer::event::automation::Automation;
use acacia_audio_mixer::event::automation::AutomationTarget;
use acacia_audio_mixer::event::parameter::ParameterDefinition;
use acacia_audio_mixer::event::parameter::ParameterFlags;
use acacia_audio_mixer::event::parameter::ParameterKind;

fn continuous(name: &str, default: f32) -> ParameterDefinition {
    ParameterDefinition {
        name: name.into(),
        kind: ParameterKind::Continuous {
            min: 0.0,
            max: 1.0,
            default,
        },
        flags: ParameterFlags::empty(),
    }
}

/// A switch that passes "weight" on and sets "fixed" itself. Each segment plays at
/// the volume its "weight" names, and at none by its own default.
fn inheriting(h: &mut Harness) -> AudioEventDefinition {
    for name in ["grass", "stone", "water"] {
        let mut data = segment(name);
        data.parameters.push(continuous("weight", 0.0));
        data.parameters.push(continuous("fixed", 0.0));
        data.automation.push(
            Automation::new(
                "weight",
                AutomationTarget::Volume,
                vec![(0.0, 0.0), (1.0, 1.0)],
            )
            .unwrap(),
        );
        define(h, name, data);
    }
    let mut switch = container(vec![rule(ANY, ANY, MusicSync::NextBeat)]);
    switch.child.parameters = [("fixed".to_string(), 0.25)].into_iter().collect();
    switch.child.inherit_parameters = true;
    let mut data = switching(switch);
    data.parameters.push(continuous("weight", 0.75));
    data.parameters.push(continuous("fixed", 0.5));
    data
}

#[test]
fn a_segment_takes_the_parameters_of_the_switch_and_follows_them() {
    for block in BLOCKS {
        let what = format!("block {block}");
        let mut h = harness();
        let data = inheriting(&mut h);
        let root = begin(&mut h, data);
        let grass = h.events.child(root).unwrap().unwrap();
        assert_eq!(h.events.parameter(grass, "weight"), Some(0.75), "{what}");
        assert_eq!(h.events.parameter(grass, "fixed"), Some(0.25), "{what}");
        let output = render_to(&mut h, 4_800, block);
        about(&output, 0, 0.5 * 0.75, &what);

        h.events.set_parameter(root, "weight", 0.5).unwrap();
        h.tick();
        assert_eq!(h.events.parameter(grass, "weight"), Some(0.5), "{what}");
        let lead = h.beat.clock_sample();
        let output = render_to(&mut h, 9_600, block);
        about(&output, 9_000 - lead, 0.5 * 0.5, &what);

        // The destination waits for its sync point and hears this as it waits.
        select(&mut h, root, "stone");
        h.tick();
        h.events.set_parameter(root, "weight", 0.25).unwrap();
        h.tick();
        let lead = h.beat.clock_sample();
        let output = render_to(&mut h, BEAT + 13_000, block);
        about(&output, BEAT + 12_000 - lead, stone(12_000) * 0.25, &what);
        let child = h.events.child(root).unwrap().unwrap();
        assert_ne!(child, grass, "{what}");
        assert_eq!(h.events.parameter(child, "weight"), Some(0.25), "{what}");
        assert_eq!(h.events.parameter(child, "fixed"), Some(0.25), "{what}");
    }
}

#[test]
fn a_segment_that_cannot_take_the_parameters_keeps_the_playing_one_and_reports() {
    let mut h = harness();
    let data = inheriting(&mut h);
    let mut refused = segment("stone");
    refused.parameters.push(ParameterDefinition {
        name: "weight".into(),
        kind: ParameterKind::Labeled {
            labels: vec!["light".into()],
            default: 0,
        },
        flags: ParameterFlags::empty(),
    });
    define(&mut h, "stone", refused);
    let root = begin(&mut h, data);
    let grass = h.events.child(root).unwrap().unwrap();
    render_to(&mut h, 9_600, 480);

    select(&mut h, root, "stone");
    h.tick();
    let error = error_of(&h, root).expect("the refused move reports");
    assert!(error.contains("inherited parameter 'weight'"), "{error}");
    let lead = h.beat.clock_sample();
    let output = render_to(&mut h, BEAT + 1_000, 480);
    about(
        &output,
        BEAT + 500 - lead,
        0.5 * 0.75,
        "past the sync point",
    );
    assert_eq!(h.events.child(root).unwrap(), Some(grass));
    assert_eq!(h.events.state(root), EventState::Playing);

    select(&mut h, root, "water");
    h.tick();
    assert_eq!(error_of(&h, root), None);
    render_to(&mut h, 2 * BEAT + 1_000, 480);
    let water = h.events.child(root).unwrap().unwrap();
    assert_ne!(water, grass);
    assert_eq!(h.events.parameter(water, "weight"), Some(0.75));
}

#[test]
fn without_the_option_a_segment_keeps_its_own_parameters() {
    let mut h = harness();
    let mut data = inheriting(&mut h);
    let Instrument::MusicSwitch(switch) = &mut data.instrument else {
        unreachable!()
    };
    switch.child.inherit_parameters = false;
    let root = begin(&mut h, data);
    let child = h.events.child(root).unwrap().unwrap();
    assert_eq!(h.events.parameter(child, "weight"), Some(0.0));
    assert_eq!(h.events.parameter(child, "fixed"), Some(0.25));
    h.events.set_parameter(root, "weight", 0.5).unwrap();
    h.tick();
    assert_eq!(h.events.parameter(child, "weight"), Some(0.0));
}

#[test]
fn a_segment_refuses_the_start_its_definition_says_it_would() {
    let mut h = harness();
    let refusal = segment("grass")
        .validate_override("ghost", 0.5)
        .unwrap_err();
    let mut switch = container(vec![rule(ANY, ANY, MusicSync::NextBeat)]);
    switch.child.parameters = [("ghost".to_string(), 0.5)].into_iter().collect();
    let root = begin(&mut h, switching(switch));
    assert_eq!(h.events.child(root).unwrap(), None);
    assert_eq!(error_of(&h, root), Some(refusal.to_string()));
}

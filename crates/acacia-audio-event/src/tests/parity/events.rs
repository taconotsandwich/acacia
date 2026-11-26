//! Events and containers, built the way a Wwise project builds them.

use super::*;
use acacia_audio_core::AudioEventId;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::EventCommand;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::SelectionMode;
use acacia_audio_event_model::TimelineAction;
use acacia_audio_event_model::schema::SwitchCase;
use acacia_audio_event_model::schema::SwitchContainer;
use acacia_audio_mixer::event::parameter::ParameterDefinition;
use acacia_audio_mixer::event::parameter::ParameterFlags;
use acacia_audio_mixer::event::parameter::ParameterKind;

const CROSSFADE_FRAMES: usize = 4_800;

fn surface() -> ParameterDefinition {
    ParameterDefinition {
        name: "surface".into(),
        kind: ParameterKind::Labeled {
            labels: vec!["grass".into(), "stone".into()],
            default: 0,
        },
        flags: ParameterFlags::empty(),
    }
}

/// A Random Container `path` over two variations of one level.
fn random(h: &mut Harness, path: &str, amplitude: f32) {
    let variations = ["soft", "hard"].map(|variation| format!("{path}/{variation}"));
    for variation in &variations {
        leaf(h, variation, amplitude);
    }
    let container = Instrument::Multi {
        clips: Vec::new(),
        selection: SelectionMode::Random,
        events: variations.into(),
        sequence: None,
    };
    asset(h, path, named(path, container));
}

/// A footstep Switch Container with a Random Container per surface: grass
/// plays at 0.5 and stone at 0.25.
fn footsteps(h: &mut Harness) -> Arc<AudioEventDefinition> {
    random(h, "grass", 0.5);
    random(h, "stone", 0.25);
    let switch = SwitchContainer {
        parameter: "surface".into(),
        cases: ["grass", "stone"]
            .map(|label| SwitchCase {
                label: label.into(),
                event: label.into(),
            })
            .into(),
        default_event: None,
        crossfade: Fade::linear(CROSSFADE_FRAMES as f32 / 48_000.0),
        child: Default::default(),
    };
    let mut data = named("footsteps", Instrument::Switch(switch));
    data.parameters = vec![surface()];
    asset(h, "footsteps", data)
}

fn child(h: &Harness, id: AudioEventId) -> AudioEventId {
    h.events.child(id).unwrap().expect("a playing child")
}

fn reference(h: &Harness, id: AudioEventId) -> &str {
    h.events.instance(id).unwrap().asset_reference()
}

fn action(command: EventCommand) -> Arc<AudioEventDefinition> {
    Arc::new(named("action", Instrument::Command { command }))
}

#[test]
fn a_set_switch_action_moves_a_footstep_switch_over_random_containers() {
    let mut h = Harness::new(256);
    let footsteps = footsteps(&mut h);
    let root = begin(&mut h, footsteps);
    frame(&mut h);
    frame(&mut h);
    let grass = child(&h, root);
    assert_eq!(reference(&h, grass), "grass");
    let variation = reference(&h, child(&h, grass));
    assert!(variation.starts_with("grass/"), "{variation}");
    level(&h.render(256), gain(0.5));
    frame(&mut h);

    // The Set Switch action names the switch event, as a Wwise action names
    // its target, and moves the instance already playing.
    begin(
        &mut h,
        action(EventCommand::SetParameter {
            event: "footsteps".into(),
            parameter: "surface".into(),
            value: 1.0,
        }),
    );
    frame(&mut h);
    assert_eq!(h.events.parameter(root, "surface"), Some(1.0));
    let output = play(&mut h, CROSSFADE_FRAMES * 2, 256);

    let stone = child(&h, root);
    assert_eq!(reference(&h, stone), "stone");
    let variation = reference(&h, child(&h, stone));
    assert!(variation.starts_with("stone/"), "{variation}");
    assert!(h.events.instance(grass).is_none(), "grass retired");
    // The surfaces crossfade rather than cut: the first block after the
    // action still carries grass, and the last is stone alone.
    assert!(output[..2].iter().all(|sample| *sample > gain(0.25) + 1e-3));
    level(&output[output.len() - 512..], gain(0.25));
}

#[test]
fn a_delayed_set_game_parameter_action_moves_the_bus_its_rtpc_drives() {
    let mut h = Harness::new(256);
    intensity_on_sfx(&mut h);

    // Rain on the SFX bus, whose event sets the RTPC to half a quarter second
    // in, the way a delayed Set Game Parameter action does.
    tone(&mut h, "rain", 0.5);
    let mut rain = named(
        "rain",
        Instrument::Single {
            clip: "rain".into(),
        },
    );
    rain.bus = "SFX".into();
    rain.timeline.actions = vec![TimelineAction {
        position_seconds: 0.25,
        command: EventCommand::SetGlobalParameter {
            parameter: "intensity".into(),
            value: 0.5,
        },
    }];
    begin(&mut h, Arc::new(rain));
    frame(&mut h);
    let before = play(&mut h, 9_600, 256);
    level(&before[before.len() - 512..], gain(0.5));
    assert_eq!(h.events.global_parameter("intensity"), Some(1.0));

    let after = play(&mut h, 9_600, 256);
    assert_eq!(h.events.global_parameter("intensity"), Some(0.5));
    level(&after[after.len() - 512..], gain(0.5) * 0.5);
}

//! Game syncs, scoped the way Wwise scopes them: Switches and RTPCs on a game
//! object, a global RTPC on a bus, and a State over the mix.

use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::AudioOwnerId;
use acacia_audio_effects::CurveShape;
use acacia_audio_effects::CurveShapeInternal as _;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::schema::ChildOptions;
use acacia_audio_event_model::schema::SwitchCase;
use acacia_audio_event_model::schema::SwitchContainer;
use acacia_audio_mixer::event::automation::Automation;
use acacia_audio_mixer::event::automation::AutomationTarget;
use acacia_audio_mixer::event::parameter::AudioEventParameterFlags;
use acacia_audio_mixer::event::parameter::AudioEventParameterInfo;
use acacia_audio_mixer::event::parameter::ParameterKind;

const CROSSFADE_FRAMES: usize = 4_800;

fn surface() -> AudioEventParameterInfo {
    AudioEventParameterInfo {
        name: "surface".into(),
        kind: ParameterKind::Labeled {
            labels: vec!["grass".into(), "stone".into()],
            default: 0,
        },
        flags: AudioEventParameterFlags::OWNER,
    }
}

/// A footstep Switch on the SFX bus, its surface a game object Switch and its
/// volume a game object RTPC, `effort`, along an S-curve.
fn footsteps(h: &mut Harness) -> Arc<AudioEventDefinition> {
    leaf(h, "grass", 0.5);
    leaf(h, "stone", 0.25);
    let switch = SwitchContainer {
        parameter: "surface".into(),
        cases: ["grass", "stone"]
            .map(|label| SwitchCase {
                label: label.into(),
                event: label.into(),
            })
            .into(),
        default_event: None,
        crossfade: AudioFade::linear(CROSSFADE_FRAMES as f32 / 48_000.0),
        child: ChildOptions {
            inherit_bus: true,
            ..Default::default()
        },
    };
    let mut data = named("footsteps", Instrument::Switch(switch));
    data.bus = "SFX".into();
    data.parameters = vec![surface(), continuous("effort", AudioEventParameterFlags::OWNER)];
    let mut effort = Automation::new("effort", AutomationTarget::Volume, vec![(0.0, 0.0), (1.0, 1.0)]).unwrap();
    effort.shape = CurveShape::SCurve;
    data.automation = vec![effort];
    asset(h, "footsteps", data)
}

/// An instance of `data` on the game object `owner`, not started yet.
fn on(h: &mut Harness, data: &Arc<AudioEventDefinition>, owner: AudioOwnerId) -> AudioEventId {
    let id = h.events.create(Arc::clone(data)).unwrap();
    h.events.set_audio_owner(id, owner).unwrap();
    id
}

fn surface_of(h: &Harness, id: AudioEventId) -> &str {
    let child = h.events.child(id).unwrap().expect("a playing surface");
    h.events.instance(child).unwrap().asset_reference()
}

fn s_curve(value: f64) -> f32 {
    CurveShape::SCurve.sample(value) as f32
}

/// The settled end of a tenth of a second.
fn settled(h: &mut Harness) -> Vec<f32> {
    let output = play(h, CROSSFADE_FRAMES * 2, 256);
    output[output.len() - 512..].to_vec()
}

#[test]
fn two_game_objects_keep_their_own_switch_and_rtpc_while_a_global_rtpc_drives_the_bus() {
    let mut h = Harness::new(256);
    intensity_on_sfx(&mut h);
    let footsteps = footsteps(&mut h);
    let hero = h.events.register_audio_owner().unwrap();
    let guard = h.events.register_audio_owner().unwrap();
    let hero_steps = on(&mut h, &footsteps, hero);
    let guard_steps = on(&mut h, &footsteps, guard);
    // The hero walks on stone with a light step; the guard has set nothing.
    h.events.set_owner_parameter(hero, "surface", 1.0).unwrap();
    h.events.set_owner_parameter(hero, "effort", 0.25).unwrap();
    for id in [hero_steps, guard_steps] {
        h.events.start(id, Quantization::Immediate).unwrap();
    }
    frame(&mut h);
    frame(&mut h);
    assert_eq!(surface_of(&h, hero_steps), "stone");
    assert_eq!(surface_of(&h, guard_steps), "grass");
    let hero_level = gain(0.25) * s_curve(0.25);
    level(&settled(&mut h), hero_level + gain(0.5));

    // A global RTPC value reaches only the object holding no value of its own.
    h.events.set_global_parameter("effort", 0.5).unwrap();
    level(&settled(&mut h), hero_level + gain(0.5) * s_curve(0.5));
    assert_eq!(h.events.parameter(hero_steps, "effort"), Some(0.25));

    // The bus RTPC scales both objects together.
    h.events.set_global_parameter("intensity", 0.5).unwrap();
    level(&settled(&mut h), (hero_level + gain(0.5) * s_curve(0.5)) * 0.5);

    // Setting the guard's Switch moves the guard alone.
    h.events.set_owner_parameter(guard, "surface", 1.0).unwrap();
    let both_on_stone = (hero_level + gain(0.25) * s_curve(0.5)) * 0.5;
    level(&settled(&mut h), both_on_stone);
    assert_eq!(surface_of(&h, hero_steps), "stone");
    assert_eq!(surface_of(&h, guard_steps), "stone");

    // A game object that goes away leaves its events on the global values.
    h.events.release_audio_owner(hero).unwrap();
    assert_eq!(h.events.parameter(hero_steps, "effort"), Some(0.5));
    assert_eq!(h.events.parameter(hero_steps, "surface"), Some(0.0));
    let output = settled(&mut h);
    assert_eq!(surface_of(&h, hero_steps), "grass");
    level(&output, (gain(0.5) + gain(0.25)) * s_curve(0.5) * 0.5);
}

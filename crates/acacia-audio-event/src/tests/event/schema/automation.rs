use super::*;
use acacia_audio_core::engine::Validate;
use acacia_audio_mixer::event::automation::Automation;
use acacia_audio_mixer::event::automation::AutomationTarget;
use acacia_audio_mixer::event::parameter::AudioEventParameterFlags;

fn automation(parameter: &str, target: AutomationTarget) -> Automation {
    Automation::new(parameter, target, vec![(0.0, 0.0), (1.0, 1.0)]).unwrap()
}

fn bus_targets() -> [AutomationTarget; 3] {
    [
        AutomationTarget::BusVolume { bus: "sfx".into() },
        AutomationTarget::BusSendLevel {
            bus: "sfx".into(),
            target_bus: "reverb".into(),
        },
        AutomationTarget::BusEffectParam {
            bus: "sfx".into(),
            slot: 1,
            index: 2,
        },
    ]
}

#[test]
fn curve_shapes_and_targets_round_trip() {
    for shape in [
        CurveShape::Linear,
        CurveShape::Log,
        CurveShape::Exponential,
        CurveShape::SCurve,
        CurveShape::Constant,
    ] {
        round_trip(&shape);
        let mut curve = automation("Distance", AutomationTarget::Volume);
        curve.shape = shape;
        round_trip(&curve);
    }
    for target in bus_targets().into_iter().chain([
        AutomationTarget::LayerVolume { layer: 3 },
        AutomationTarget::LayerPlaybackRate { layer: 4 },
    ]) {
        round_trip(&target);
        round_trip(&automation("level", target));
    }
}

#[test]
fn owner_scope_round_trips_and_excludes_global() {
    round_trip(&AudioEventParameterFlags::OWNER);
    round_trip(&continuous("level", AudioEventParameterFlags::OWNER));
    continuous("level", AudioEventParameterFlags::OWNER).validate().unwrap();
    assert_invalid(
        continuous(
            "level",
            AudioEventParameterFlags::OWNER | AudioEventParameterFlags::GLOBAL,
        )
        .validate(),
        "flags",
    );
}

#[test]
fn layer_targets_must_name_a_layer() {
    for target in [
        AutomationTarget::LayerVolume { layer: 1 },
        AutomationTarget::LayerPlaybackRate { layer: 1 },
    ] {
        let mut definition = event(Instrument::Layered {
            layers: vec![layer("audio://a"), layer("audio://b")],
        });
        definition.automation = vec![automation("Distance", target.clone())];
        definition.validate().unwrap();

        definition.instrument = Instrument::Layered {
            layers: vec![layer("audio://a")],
        };
        assert_invalid(definition.validate(), "automation[0].target.layer");

        definition.instrument = Instrument::Single {
            clip: "audio://a".into(),
        };
        assert_invalid(definition.validate(), "automation[0].target.layer");
    }
}

#[test]
fn events_refuse_bus_targets_for_good() {
    for target in bus_targets() {
        for flags in [
            AudioEventParameterFlags::GLOBAL,
            AudioEventParameterFlags::OWNER,
            AudioEventParameterFlags::empty(),
        ] {
            let mut definition = single();
            definition.parameters = vec![continuous("level", flags)];
            definition.automation = vec![automation("level", target.clone())];
            assert_invalid(definition.validate(), "automation[0].target.bus");
            assert_invalid(definition.validate(), "project bus binding table");
        }
    }
}

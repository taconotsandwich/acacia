use super::*;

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

fn global_driver() -> AudioEventDefinition {
    let mut definition = single();
    definition.parameters = vec![continuous("level", ParameterFlags::GLOBAL)];
    definition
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
    round_trip(&ParameterFlags::OWNER);
    round_trip(&continuous("level", ParameterFlags::OWNER));
    continuous("level", ParameterFlags::OWNER)
        .validate()
        .unwrap();
    assert_invalid(
        continuous("level", ParameterFlags::OWNER | ParameterFlags::GLOBAL).validate(),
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
fn bus_targets_need_a_global_driver() {
    for target in bus_targets() {
        let mut definition = global_driver();
        definition.automation = vec![automation("level", target.clone())];
        definition.validate().unwrap();

        definition.parameters = vec![continuous("level", ParameterFlags::OWNER)];
        assert_invalid(definition.validate(), "global parameter");

        definition.parameters = vec![continuous("level", ParameterFlags::empty())];
        assert_invalid(definition.validate(), "global parameter");

        definition.automation = vec![automation("Distance", target)];
        assert_invalid(definition.validate(), "global parameter");
    }
}

#[test]
fn bus_targets_reject_invalid_names() {
    for (target, expected) in [
        (
            AutomationTarget::BusVolume { bus: String::new() },
            "target.bus",
        ),
        (
            AutomationTarget::BusEffectParam {
                bus: String::new(),
                slot: 0,
                index: 0,
            },
            "target.bus",
        ),
        (
            AutomationTarget::BusSendLevel {
                bus: "sfx".into(),
                target_bus: String::new(),
            },
            "target.bus",
        ),
        (
            AutomationTarget::BusSendLevel {
                bus: "sfx".into(),
                target_bus: "sfx".into(),
            },
            "target.target_bus",
        ),
    ] {
        let mut definition = global_driver();
        definition.automation = vec![automation("level", target)];
        assert_invalid(definition.validate(), expected);
    }
}

//! The sync panels' rules that hold without an editor. The editor test
//! `audio_sync` drives them through the real window and routes.

use acacia_audio::{
    AudioEventDefinition, Automation, AutomationTarget, BuiltinParameter, EventCommand, Instrument,
    ParameterDefinition, ParameterFlags, ParameterKind,
};
use acacia_audio_effects::CurveShape;
use acacia_editor_rs::{CurveDomain, CurveEditor};

use super::automation::{
    label_note, new_curve, parse_points, parse_target, points_text, target_text,
};
use super::curve::{AutomationDomain, control_points, y_axis};
use super::parameters::{ParameterForm, parameter_line};
use crate::curve::{curve_surface, parameter_axis};
use acacia_audio_session_editor::catalog::EVENT_DATA_TYPE;
use acacia_audio_session_editor::document::{document_table, merge_document, panels_for};

pub(super) const EVENT: &str = "# Footsteps on every surface.\ntype = \"acacia.audio.audioevent\"\nname = \"footstep\"\nbus = \"Music\"\npriority = 128\nmax_instances = 4\nstealing = \"none\"\n\n[instrument]\ntype = \"single\"\nclip = \"project://assets/step.wav\"\n";

const SHAPES: [CurveShape; 5] = [
    CurveShape::Linear,
    CurveShape::Log,
    CurveShape::Exponential,
    CurveShape::SCurve,
    CurveShape::Constant,
];

pub(super) fn event() -> AudioEventDefinition {
    toml::from_str(EVENT).unwrap()
}

fn with_parameter(kind: ParameterKind) -> AudioEventDefinition {
    let mut event = event();
    event.parameters.push(ParameterDefinition {
        name: "surface".to_string(),
        kind,
        flags: ParameterFlags::empty(),
    });
    event
}

fn labeled(labels: &[&str]) -> ParameterKind {
    ParameterKind::Labeled {
        labels: labels.iter().map(ToString::to_string).collect(),
        default: 0,
    }
}

fn form(kind: &str, min: &str, max: &str, default: &str) -> ParameterForm {
    ParameterForm {
        name: "surface".to_string(),
        kind: kind.to_string(),
        min: min.to_string(),
        max: max.to_string(),
        default: default.to_string(),
        labels: String::new(),
        scope: "instance".to_string(),
        flags: String::new(),
    }
}

#[test]
fn the_panels_follow_the_event_panels_and_precede_the_source() {
    crate::initialize_editor_registry();
    let titles: Vec<&str> = panels_for(EVENT_DATA_TYPE)
        .iter()
        .map(|panel| panel.title)
        .collect();
    let at = |title: &str| titles.iter().position(|known| *known == title).unwrap();
    assert!(at("General") < at("Parameters"));
    assert!(at("Parameters") < at("Automation"));
    assert!(at("Automation") < at("Modulators"));
    assert!(at("Modulators") < at("Concurrency"));
    assert!(at("Concurrency") < at("Source"));
}

#[test]
fn a_continuous_range_holds_at_its_boundaries() {
    assert!(form("continuous", "0", "1", "0").definition().is_ok());
    assert!(form("continuous", "0", "1", "1").definition().is_ok());
    assert!(
        form("continuous", "-1.5", "-1.5", "-1.5")
            .definition()
            .is_ok()
    );
    assert!(form("continuous", "0", "1", "1.5").definition().is_err());
    assert!(form("continuous", "0", "1", "-0.5").definition().is_err());
    assert!(form("continuous", "1", "0", "0.5").definition().is_err());
    assert!(form("continuous", "0", "inf", "0").definition().is_err());
    assert!(form("continuous", "NaN", "1", "0").definition().is_err());
    let refused = form("continuous", "low", "1", "0")
        .definition()
        .unwrap_err();
    assert!(refused.contains("Minimum 'low'"), "{refused}");
}

#[test]
fn a_discrete_range_holds_to_the_ends_of_its_integers() {
    let widest = form("discrete", "-2147483648", "2147483647", "0")
        .definition()
        .unwrap();
    assert_eq!(
        widest.kind,
        ParameterKind::Discrete {
            min: i32::MIN,
            max: i32::MAX,
            default: 0
        }
    );
    assert!(
        form("discrete", "0", "2147483648", "0")
            .definition()
            .is_err()
    );
    assert!(form("discrete", "0", "4", "2.5").definition().is_err());
    assert!(form("discrete", "0", "4", "5").definition().is_err());
    assert!(form("discrete", "3", "3", "3").definition().is_ok());
}

#[test]
fn a_form_refuses_what_it_cannot_name() {
    assert!(
        form("gradient", "0", "1", "0")
            .definition()
            .unwrap_err()
            .contains("not a kind")
    );
    let mut scoped = form("continuous", "0", "1", "0");
    scoped.scope = "world".to_string();
    assert!(scoped.definition().unwrap_err().contains("not a scope"));
    let mut flagged = form("continuous", "0", "1", "0");
    flagged.flags = "read_only loud".to_string();
    assert!(flagged.definition().unwrap_err().contains("'loud'"));
    let mut unnamed = form("continuous", "0", "1", "0");
    unnamed.name = String::new();
    assert!(unnamed.definition().is_err());
}

#[test]
fn labels_round_trip_as_written() {
    let mut labels = form("labeled", "", "", "Wet, slick grass");
    labels.labels = "Gravel\nWet, slick grass\n  indented\n石畳\n".to_string();
    let definition = labels.definition().unwrap();
    assert_eq!(
        definition.kind,
        ParameterKind::Labeled {
            labels: vec![
                "Gravel".to_string(),
                "Wet, slick grass".to_string(),
                "  indented".to_string(),
                "石畳".to_string()
            ],
            default: 1
        }
    );
    let shown = ParameterForm::of(&definition);
    assert_eq!(shown.labels, "Gravel\nWet, slick grass\n  indented\n石畳");
    assert_eq!(shown.default, "Wet, slick grass");
    assert_eq!(shown.definition().unwrap(), definition);

    let text = toml::to_string(&definition).unwrap();
    let read: ParameterDefinition = toml::from_str(&text).unwrap();
    assert_eq!(read, definition);
}

#[test]
fn labels_that_cannot_be_told_apart_are_refused() {
    let with_labels = |labels: &str, default: &str| {
        let mut form = form("labeled", "", "", default);
        form.labels = labels.to_string();
        form.definition()
    };
    assert!(
        with_labels("Grass\nGrass", "Grass")
            .unwrap_err()
            .contains("twice")
    );
    assert!(
        with_labels("Grass\n\nStone", "Grass")
            .unwrap_err()
            .contains("line 2")
    );
    assert!(
        with_labels("Grass\nStone", "Sand")
            .unwrap_err()
            .contains("'Sand'")
    );
    assert!(with_labels("", "").is_err());
}

#[test]
fn scope_and_flags_round_trip() {
    for (scope, flag) in [
        ("instance", ParameterFlags::empty()),
        ("global", ParameterFlags::GLOBAL),
        ("owner", ParameterFlags::OWNER),
    ] {
        let mut scoped = form("discrete", "0", "4", "2");
        scoped.scope = scope.to_string();
        scoped.flags = "read_only velocity hold_on_stop".to_string();
        let definition = scoped.definition().unwrap();
        assert_eq!(
            definition.flags,
            flag | ParameterFlags::READ_ONLY
                | ParameterFlags::VELOCITY
                | ParameterFlags::HOLD_ON_STOP
        );
        assert_eq!(ParameterForm::of(&definition), scoped);
        let line = parameter_line(&definition);
        assert!(
            line.contains(scope) && line.contains("hold_on_stop"),
            "{line}"
        );
    }
}

#[test]
fn every_target_of_an_event_round_trips_through_its_text() {
    for target in [
        AutomationTarget::Volume,
        AutomationTarget::PlaybackRate,
        AutomationTarget::Transposition,
        AutomationTarget::EffectParam { slot: 7, index: 3 },
        AutomationTarget::SendLevel {
            target_bus: "Reverb  Long".to_string(),
        },
        AutomationTarget::LayerVolume { layer: 2 },
        AutomationTarget::LayerPlaybackRate { layer: 0 },
    ] {
        assert_eq!(parse_target(&target_text(&target)).unwrap(), target);
    }
}

#[test]
fn a_target_that_is_not_an_events_is_refused() {
    for text in [
        "",
        "pitch",
        "volume 1",
        "effect_param 1",
        "effect_param a 1",
    ] {
        assert!(parse_target(text).is_err(), "{text}");
    }
    assert!(
        parse_target("effect_param 256 0")
            .unwrap_err()
            .contains("Slot")
    );
    assert!(parse_target("send_level").is_err());
    for text in [
        "bus_volume Music",
        "bus_send_level Music Reverb",
        "bus_effect_param Music 0 0",
    ] {
        assert!(parse_target(text).unwrap_err().contains("every instance"));
    }
}

fn automate(event: &mut AudioEventDefinition, parameter: &str, target: AutomationTarget) {
    event
        .automation
        .push(Automation::new(parameter, target, vec![(0.0, 1.0), (1.0, 0.5)]).unwrap());
}

/// What the event's own validate refuses, which import, the runtime loader
/// and the editor's save all hold it to.
fn errors(event: &AudioEventDefinition) -> Vec<String> {
    event
        .validate()
        .err()
        .map(|error| error.to_string())
        .into_iter()
        .collect()
}

#[test]
fn the_importer_refuses_what_an_event_cannot_drive() {
    let refused = |event: &AudioEventDefinition| event.validate().unwrap_err().to_string();

    let mut unknown = event();
    automate(&mut unknown, "surface", AutomationTarget::Volume);
    assert!(refused(&unknown).contains("unknown parameter 'surface'"));

    let mut layer = event();
    automate(
        &mut layer,
        "Distance",
        AutomationTarget::LayerVolume { layer: 9 },
    );
    assert!(refused(&layer).contains("no such layer"));

    let mut silent = event();
    silent.instrument = Instrument::Command {
        command: EventCommand::SetGlobalParameter {
            parameter: "Tension".to_string(),
            value: 1.0,
        },
    };
    automate(&mut silent, "Distance", AutomationTarget::Transposition);
    assert!(refused(&silent).contains("no audio to transpose"));

    let mut builtin = event();
    automate(&mut builtin, "Distance", AutomationTarget::Transposition);
    assert!(builtin.validate().is_ok());
}

#[test]
fn a_target_the_runtime_would_refuse_while_playing_is_refused_on_import() {
    let mut slots = event();
    automate(
        &mut slots,
        "Distance",
        AutomationTarget::EffectParam { slot: 7, index: 0 },
    );
    assert!(errors(&slots).is_empty());
    automate(
        &mut slots,
        "Distance",
        AutomationTarget::EffectParam { slot: 8, index: 0 },
    );
    let found = errors(&slots);
    assert_eq!(found.len(), 1);
    assert!(found[0].contains("automation[1].target") && found[0].contains("slot 8"));

    let send = |target_bus: &str| AutomationTarget::SendLevel {
        target_bus: target_bus.to_string(),
    };
    let mut to_itself = event();
    automate(&mut to_itself, "Distance", send("Music"));
    assert!(errors(&to_itself)[0].contains("cannot send to itself"));

    let mut from_master = event();
    from_master.bus = "Master".to_string();
    automate(&mut from_master, "Distance", send("Music"));
    assert!(errors(&from_master)[0].contains("has no sends"));

    let mut negative = event();
    negative
        .automation
        .push(Automation::new("Distance", send("Reverb"), vec![(0.0, 1.0), (1.0, -0.5)]).unwrap());
    assert!(errors(&negative)[0].contains("cannot be negative"));

    let mut fine = event();
    automate(&mut fine, "Distance", send("Reverb"));
    assert!(errors(&fine).is_empty());
}

#[test]
fn points_round_trip_through_their_text() {
    let points = vec![(0.0, 1.0), (0.1, -0.333), (1000.5, 2.0)];
    assert_eq!(parse_points(&points_text(&points)).unwrap(), points);
    assert_eq!(
        parse_points(" 0 : 1 ,1:2 ").unwrap(),
        vec![(0.0, 1.0), (1.0, 2.0)]
    );
    assert!(parse_points("").is_err());
    assert!(parse_points("0:1, 1").unwrap_err().contains("'1'"));
    assert!(parse_points("a:1").unwrap_err().contains("'a'"));
}

#[test]
fn the_x_axis_follows_the_parameter() {
    let axis = |kind| parameter_axis(&with_parameter(kind), "surface");

    let continuous = axis(ParameterKind::Continuous {
        min: -1.0,
        max: 1.0,
        default: 0.0,
    });
    assert_eq!(continuous.range, [-1.0, 1.0]);
    assert_eq!(continuous.snap, Some(0.01));

    let discrete = axis(ParameterKind::Discrete {
        min: 2,
        max: 5,
        default: 2,
    });
    assert_eq!(discrete.range, [2.0, 5.0]);
    assert_eq!(discrete.snap, Some(1.0));

    let labels = axis(labeled(&["Grass", "Stone", "Sand"]));
    assert_eq!(labels.range, [0.0, 2.0]);
    assert_eq!(labels.snap, Some(1.0));

    // One value still needs an axis to draw on.
    assert_eq!(axis(labeled(&["Only"])).range, [0.0, 1.0]);
    let fixed = ParameterKind::Continuous {
        min: 3.0,
        max: 3.0,
        default: 3.0,
    };
    assert_eq!(axis(fixed).range, [3.0, 4.0]);
}

#[test]
fn the_x_axis_of_a_builtin_is_finite_and_a_parameter_may_shadow_it() {
    let plain = event();
    for builtin in BuiltinParameter::ALL {
        let axis = parameter_axis(&plain, builtin.name());
        assert!(axis.range[0].is_finite() && axis.range[1].is_finite());
        assert!(axis.range[0] < axis.range[1]);
    }
    assert_eq!(parameter_axis(&plain, "Direction").range, [-180.0, 180.0]);
    assert_eq!(parameter_axis(&plain, "Distance").range, [0.0, 100.0]);
    assert_eq!(parameter_axis(&plain, "Distance").unit, "m");

    let mut shadowed = with_parameter(labeled(&["Near", "Far"]));
    shadowed.parameters[0].name = "Distance".to_string();
    assert_eq!(parameter_axis(&shadowed, "Distance").range, [0.0, 1.0]);
}

#[test]
fn the_y_axis_follows_the_target_and_widens_for_a_point_beyond_it() {
    assert_eq!(y_axis(&AutomationTarget::Volume).range, [0.0, 2.0]);
    assert_eq!(y_axis(&AutomationTarget::PlaybackRate).range, [0.0625, 4.0]);
    assert_eq!(
        y_axis(&AutomationTarget::Transposition).range,
        [-24.0, 24.0]
    );
    assert_eq!(y_axis(&AutomationTarget::Transposition).snap, Some(0.5));

    let wide = Automation::new(
        "Distance",
        AutomationTarget::EffectParam { slot: 0, index: 0 },
        vec![(-5.0, 2000.0), (500.0, 0.0)],
    )
    .unwrap();
    let domain = AutomationDomain::of(&event(), &wide);
    assert_eq!(domain.x_axis().range, [-5.0, 500.0]);
    assert_eq!(domain.y_axis().range, [0.0, 2000.0]);
}

#[test]
fn a_new_curve_rests_across_the_parameter() {
    let plain = event();
    assert_eq!(
        new_curve(&plain, "Direction", &AutomationTarget::Volume),
        vec![(-180.0, 1.0), (180.0, 1.0)]
    );
    assert_eq!(
        new_curve(&plain, "Direction", &AutomationTarget::Transposition),
        vec![(-180.0, 0.0), (180.0, 0.0)]
    );
    let labels = with_parameter(labeled(&["Grass", "Stone"]));
    assert_eq!(
        new_curve(&labels, "surface", &AutomationTarget::PlaybackRate),
        vec![(0.0, 1.0), (1.0, 1.0)]
    );
}

#[test]
fn the_line_samples_what_the_runtime_evaluates() {
    let plain = event();
    let mut middles = Vec::new();
    for shape in SHAPES {
        let mut automation = Automation::new(
            "Distance",
            AutomationTarget::Volume,
            vec![(0.0, 0.0), (0.5, 1.0), (1.0, 0.25)],
        )
        .unwrap();
        automation.shape = shape;
        let domain = AutomationDomain::of(&plain, &automation);
        let points = control_points(&automation);
        for step in -2..=22 {
            let x = f64::from(step) / 20.0;
            assert_eq!(
                domain.sample(&points, x) as f32,
                automation.evaluate(x as f32),
                "{shape:?} at {x}"
            );
        }
        middles.push(domain.sample(&points, 0.125));
    }
    // Linear and the S curve agree at the middle of a span, so look at a quarter.
    let differ = middles
        .iter()
        .enumerate()
        .all(|(index, one)| middles[index + 1..].iter().all(|other| other != one));
    assert!(differ, "{middles:?}");
}

#[test]
fn one_shape_stands_for_the_whole_curve() {
    let automation = Automation::new(
        "Distance",
        AutomationTarget::Volume,
        vec![(0.0, 0.0), (0.5, 1.0), (1.0, 0.25)],
    )
    .unwrap();
    let domain = AutomationDomain::of(&event(), &automation);
    let mut points = control_points(&automation);
    domain.set_interpolation(&mut points, 1, CurveShape::SCurve);
    assert!(
        points
            .iter()
            .all(|point| point.interpolation == CurveShape::SCurve)
    );
}

#[test]
fn a_gesture_stays_on_the_axes_and_writes_a_curve_the_importer_takes() {
    let mut event = with_parameter(labeled(&["Grass", "Stone", "Sand"]));
    let automation = Automation::new(
        "surface",
        AutomationTarget::Volume,
        vec![(0.0, 1.0), (2.0, 1.0)],
    )
    .unwrap();
    let domain = AutomationDomain::of(&event, &automation);
    let mut editor = CurveEditor::new(
        curve_surface::<AutomationDomain>().unwrap(),
        domain,
        control_points(&automation),
    )
    .unwrap();

    // Up past the top of the surface, and across only to whole labels.
    assert!(editor.press_point(1, [400.0, 100.0]));
    assert!(editor.drag_to([230.0, -9000.0]));
    let edit = editor.release().unwrap();
    assert_eq!(edit.previous, control_points(&automation));
    let moved = edit.points[1];
    assert_eq!(moved.y, 2.0);
    assert_eq!(moved.x.fract(), 0.0);
    assert!((1.0..=2.0).contains(&moved.x), "{}", moved.x);

    let pairs = edit
        .points
        .iter()
        .map(|point| (point.x as f32, point.y as f32))
        .collect();
    event
        .automation
        .push(Automation::new("surface", AutomationTarget::Volume, pairs).unwrap());
    event.validate().unwrap();

    // A curve keeps one point, which the runtime can still evaluate.
    assert!(editor.select(Some(1)).is_ok());
    assert!(editor.delete_selected().is_some());
    assert!(editor.select(Some(0)).is_ok());
    assert!(editor.delete_selected().is_none());
}

#[test]
fn a_curve_the_pool_cannot_show_stays_off_the_control() {
    let plain = event();
    let points = (0..13).map(|index| (index as f32, 1.0)).collect();
    let long = Automation::new("Distance", AutomationTarget::Volume, points).unwrap();
    let domain = AutomationDomain::of(&plain, &long);
    assert!(
        CurveEditor::new(
            curve_surface::<AutomationDomain>().unwrap(),
            domain,
            control_points(&long)
        )
        .is_err()
    );
}

#[test]
fn a_labeled_axis_says_what_its_numbers_stand_for() {
    let event = with_parameter(labeled(&["Grass", "Stone"]));
    let on_labels = Automation::new("surface", AutomationTarget::Volume, vec![(0.0, 1.0)]).unwrap();
    assert_eq!(label_note(&event, &on_labels), "0 = Grass, 1 = Stone");
    let on_distance =
        Automation::new("Distance", AutomationTarget::Volume, vec![(0.0, 1.0)]).unwrap();
    assert_eq!(label_note(&event, &on_distance), "");
}

/// Change the event in `source` as a panel's save does, through the document.
pub(super) fn merged(source: &str, change: impl FnOnce(&mut AudioEventDefinition)) -> String {
    let read: AudioEventDefinition = toml::from_str(source).unwrap();
    let before = document_table(&read).unwrap();
    let mut changed = read.clone();
    change(&mut changed);
    let after = document_table(&changed).unwrap();
    merge_document(source, &before, &after).unwrap()
}

#[test]
fn parameters_and_curves_round_trip_through_the_document() {
    let mut shaped = Automation::new(
        "surface",
        AutomationTarget::EffectParam { slot: 1, index: 2 },
        vec![(0.0, 0.25), (1.0, 0.75)],
    )
    .unwrap();
    shaped.shape = CurveShape::SCurve;
    let definition = {
        let mut form = form("labeled", "", "", "Stone");
        form.labels = "Grass\nStone".to_string();
        form.scope = "global".to_string();
        form.definition().unwrap()
    };
    let written = merged(EVENT, |event| {
        event.parameters.push(definition.clone());
        event.automation.push(shaped.clone());
    });
    assert!(
        written.starts_with("# Footsteps on every surface."),
        "{written}"
    );
    assert!(
        written.contains("clip = \"project://assets/step.wav\""),
        "{written}"
    );

    let read: AudioEventDefinition = toml::from_str(&written).unwrap();
    read.validate().unwrap();
    assert_eq!(read.parameters, vec![definition]);
    assert_eq!(read.automation, vec![shaped]);

    // Taking them out again leaves the document as it started.
    let back = merged(&written, |event| {
        event.parameters.clear();
        event.automation.clear();
    });
    let read: AudioEventDefinition = toml::from_str(&back).unwrap();
    assert_eq!(read, event());
}

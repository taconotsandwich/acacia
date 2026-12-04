//! A crossfade on the curve control holds the runtime's own values, and the
//! line it draws is the gain the runtime plays.

use std::sync::Arc;

use acacia_audio::{AudioEventDefinition, EventLayer, Instrument, ParameterDefinition, ParameterFlags, ParameterKind};
use acacia_audio_effects::CurveShape;
use acacia_audio_event_model::layer_crossfade::LayerCrossfade;
use acacia_editor_rs::ui::presentation::UiActionEvent as PanelAction;
use acacia_editor_rs::ui::{
    UiActionBatch, UiActionCursor, UiActionEvent, UiActionModifiers, UiActionPayload, UiActionPayloadData, UiElementId,
    UiEventId, UiEventPhase, UiMessage, UiMessageRootKind, UiMessageWriter, UiOptionActionReadError, UiPointerButton,
    UiPointerButtons, UiPointerFacts, UiPointerId, UiPointerType, UiSliceRef, UiUnitScalar,
};
use acacia_editor_rs::{CurveEditor, CurvePoint};

use super::super::blend::{add_crossfade, remove_crossfade, write_points};
use super::super::blend_curve::{BlendCurve, BlendDomain, crossfade_curve, crossfade_of, gain, points_of};
use super::{EVENT, Runtime, SEED, authored, parse};
use crate::curve::{CurveOutcome, curve_surface, parameter_axis};

const SHAPES: [CurveShape; 5] = [
    CurveShape::Linear,
    CurveShape::Log,
    CurveShape::Exponential,
    CurveShape::SCurve,
    CurveShape::Constant,
];

fn crossfade(start: f32, end: f32, fade_in: f32, fade_out: f32, shape: CurveShape) -> LayerCrossfade {
    LayerCrossfade {
        parameter: "mix".to_owned(),
        start,
        end,
        fade_in,
        fade_out,
        shape,
    }
}

fn parameter(name: &str, kind: ParameterKind) -> ParameterDefinition {
    ParameterDefinition {
        name: name.to_owned(),
        kind,
        flags: ParameterFlags::default(),
    }
}

/// Layers on the clip `one`, over a parameter `mix` from nothing to one.
fn blended(fades: Vec<Option<LayerCrossfade>>) -> AudioEventDefinition {
    let mut event = parse(EVENT);
    event.parameters.push(parameter(
        "mix",
        ParameterKind::Continuous {
            min: 0.0,
            max: 1.0,
            default: 0.0,
        },
    ));
    event.instrument = Instrument::Layered {
        layers: fades
            .into_iter()
            .map(|crossfade| EventLayer {
                clip: "one".to_owned(),
                crossfade,
                ..EventLayer::default()
            })
            .collect(),
    };
    event
}

fn first_crossfade(event: &AudioEventDefinition) -> LayerCrossfade {
    let Instrument::Layered { layers } = &event.instrument else {
        panic!("the event is layered");
    };
    layers[0].crossfade.clone().expect("the layer has a crossfade")
}

#[test]
fn the_curve_takes_a_crossfade_and_gives_it_back_to_the_bit() {
    let cases = [
        (0.0, 1.0, 0.25, 0.25),
        (0.0, 1.0, 0.0, 0.0),
        (0.0, 1.0, 1.0, 0.0),
        (0.0, 1.0, 0.0, 1.0),
        (0.0, 1.0, 0.5, 0.5),
        (-180.0, 180.0, 30.5, 12.125),
        (0.1, 0.7, 0.2, 0.3),
    ];
    for shape in SHAPES {
        for (start, end, fade_in, fade_out) in cases {
            let authored = crossfade(start, end, fade_in, fade_out, shape);
            let event = blended(vec![Some(authored.clone())]);
            event.validate().unwrap();
            let points = points_of(&authored);
            assert_eq!(crossfade_of("mix", &points).unwrap(), authored);
            let domain = BlendDomain::of(&event, &authored);
            CurveEditor::new(curve_surface::<BlendDomain>().unwrap(), domain, points).unwrap();
        }
    }
}

#[test]
fn the_line_is_the_gain_the_runtime_plays() {
    for shape in SHAPES {
        let fade = crossfade(0.25, 0.75, 0.125, 0.25, shape);
        let event = Arc::new(blended(vec![Some(fade.clone())]));
        let mut runtime = Runtime::new(SEED);
        runtime.clip("one", 48_000);
        let id = runtime.start(&event);
        runtime.tick();
        for step in 0..=40 {
            let value = step as f32 / 40.0;
            runtime.events.set_parameter(id, "mix", value).unwrap();
            runtime.tick();
            let voices = runtime.voices();
            assert_eq!(voices.len(), 1);
            assert_eq!(voices[0].volume, gain(&fade, value), "{shape:?} at {value}");
        }
    }
}

#[test]
fn a_dragged_corner_writes_what_the_runtime_reads() {
    let fade = crossfade(0.0, 1.0, 0.25, 0.25, CurveShape::SCurve);
    let mut event = blended(vec![Some(fade.clone())]);
    let domain = BlendDomain::of(&event, &fade);
    let mut editor = CurveEditor::new(curve_surface::<BlendDomain>().unwrap(), domain, points_of(&fade)).unwrap();

    // The surface is 400 pixels across one unit, so 40 is a tenth.
    assert!(editor.press_point(1, [100.0, 40.0]));
    for x in [110.0, 120.0, 130.0, 140.0] {
        assert!(editor.drag_to([x, 40.0]));
    }
    let edit = editor.release().expect("the drag moved the corner");
    write_points(&mut event, 0, &edit.points).unwrap();
    event.validate().unwrap();

    let written = first_crossfade(&event);
    assert_eq!(written.fade_in, 0.35);
    assert_eq!(written.fade_out, 0.25);
    assert_eq!((written.start, written.end), (0.0, 1.0));
    assert_eq!(written.shape, CurveShape::SCurve);
    assert_eq!(written.parameter, "mix");
    for step in 0..=20 {
        let x = f64::from(step) / 20.0;
        assert_eq!(editor.sample(x), f64::from(gain(&written, x as f32)));
    }
}

#[test]
fn zooming_the_view_leaves_the_values() {
    let fade = crossfade(0.0, 1.0, 0.25, 0.25, CurveShape::Linear);
    let event = blended(vec![Some(fade.clone())]);
    let domain = BlendDomain::of(&event, &fade);
    let mut editor = CurveEditor::new(curve_surface::<BlendDomain>().unwrap(), domain, points_of(&fade)).unwrap();
    editor.zoom(2.0).unwrap();
    assert_eq!(crossfade_of("mix", editor.points()).unwrap(), fade);
}

const CLICK: (UiEventId, UiEventPhase) = (UiEventId::Click, UiEventPhase::End);
const PRESS: (UiEventId, UiEventPhase) = (UiEventId::Press, UiEventPhase::Start);
const MOVE: (UiEventId, UiEventPhase) = (UiEventId::Hover, UiEventPhase::Update);
const RELEASE: (UiEventId, UiEventPhase) = (UiEventId::Press, UiEventPhase::End);

/// An action batch holding nothing: the arena a panel's action is read against.
fn arena() -> Vec<u8> {
    UiMessageWriter::new(UiMessageRootKind::ActionBatch)
        .finish(&UiActionBatch {
            first_cursor: UiActionCursor::new(0),
            next_cursor: UiActionCursor::new(0),
            error: UiOptionActionReadError::none(),
            events: UiSliceRef::EMPTY,
        })
        .unwrap()
}

/// The primary pointer at `at`, in window units, reporting `what`.
fn pointer((event, phase): (UiEventId, UiEventPhase), at: [f32; 2]) -> UiActionEvent {
    let facts = UiPointerFacts {
        pointer: UiPointerId::new(1),
        pointer_type: UiPointerType::Mouse,
        button: UiPointerButton::Primary,
        buttons: UiPointerButtons::PRIMARY,
        window_x: at[0],
        window_y: at[1],
        delta_x: 0.0,
        delta_y: 0.0,
        pressure: UiUnitScalar::ONE,
        click_count: 1,
    };
    UiActionEvent::new(
        1,
        1,
        1,
        UiElementId::new(1, 1),
        event.at(phase),
        UiActionModifiers::EMPTY,
        UiActionPayload::new(UiActionPayloadData::Pointer(facts)),
    )
    .unwrap()
}

#[test]
fn the_zoom_buttons_scale_the_view_a_drag_travels_and_zooming_out_undoes_zooming_in() {
    let fade = crossfade(0.0, 1.0, 0.25, 0.25, CurveShape::Linear);
    let event = blended(vec![Some(fade.clone())]);
    let arena = arena();
    let message = UiMessage::parse(&arena).unwrap();
    let act = |curve: &mut BlendCurve, id: &str, what, at| {
        curve
            .action(
                id,
                &PanelAction {
                    event: pointer(what, at),
                    message,
                },
            )
            .unwrap()
    };
    // The fade-in after the clicks `zooms`, then the top corner dragged 40
    // pixels to the right.
    let dragged = |zooms: &[&str]| {
        let mut curve = BlendCurve::default();
        assert_eq!(curve.show(Some(crossfade_curve(&event, &fade))).unwrap(), None);
        for zoom in zooms {
            let outcome = act(&mut curve, zoom, CLICK, [0.0, 0.0]);
            assert!(matches!(outcome, CurveOutcome::Redraw), "{zoom}");
        }
        let corner = "blend-point-1";
        assert!(matches!(
            act(&mut curve, corner, PRESS, [100.0, 40.0]),
            CurveOutcome::Redraw
        ));
        assert!(matches!(
            act(&mut curve, corner, MOVE, [140.0, 40.0]),
            CurveOutcome::Redraw
        ));
        let CurveOutcome::Edit(edit) = act(&mut curve, corner, RELEASE, [140.0, 40.0]) else {
            panic!("releasing a moved corner writes it");
        };
        crossfade_of("mix", &edit.points).unwrap().fade_in
    };

    // The whole unit spans 400 pixels; zoomed in, half of it does.
    assert_eq!(dragged(&[]), 0.35);
    assert_eq!(dragged(&["blend-zoom-in"]), 0.3);
    assert_eq!(dragged(&["blend-zoom-in", "blend-zoom-out"]), 0.35);
    // The view never shows more than the axis, so zooming out first is no change.
    assert_eq!(dragged(&["blend-zoom-out"]), 0.35);
}

#[test]
fn a_curve_that_never_reaches_full_level_writes_nothing() {
    let fade = crossfade(0.0, 1.0, 0.25, 0.25, CurveShape::Linear);
    let mut event = blended(vec![Some(fade.clone())]);
    let silent = [
        CurvePoint::new(0.0, 0.0, CurveShape::Linear),
        CurvePoint::new(1.0, 0.0, CurveShape::Linear),
    ];
    let reason = write_points(&mut event, 0, &silent).unwrap_err();
    assert!(reason.contains("full level"), "{reason}");
    assert_eq!(first_crossfade(&event), fade);
}

#[test]
fn rounding_to_the_runtimes_precision_keeps_the_fades_in_the_range() {
    for start in [0.0, 0.1, -3.3] {
        for step in 1..1000 {
            let end = f64::from(start as f32) + 1.0;
            let top = f64::from(start as f32) + f64::from(step) / 1000.0;
            let points = [
                CurvePoint::new(f64::from(start as f32), 0.0, CurveShape::Linear),
                CurvePoint::new(top, 1.0, CurveShape::Linear),
                CurvePoint::new(end, 0.0, CurveShape::Linear),
            ];
            let mut event = blended(vec![Some(crossfade(0.0, 1.0, 0.0, 0.0, CurveShape::Linear))]);
            write_points(&mut event, 0, &points).unwrap();
            event.validate().unwrap();
        }
    }
}

#[test]
fn a_shape_is_the_whole_curves_and_persists() {
    let fade = crossfade(0.0, 1.0, 0.25, 0.25, CurveShape::Linear);
    let mut event = blended(vec![Some(fade.clone())]);
    let mut curve = BlendCurve::default();
    assert_eq!(
        curve
            .show(Some(super::super::blend_curve::crossfade_curve(&event, &fade)))
            .unwrap(),
        None
    );
    let edit = curve.set_shape(CurveShape::Log).unwrap().expect("a change");
    write_points(&mut event, 0, &edit.points).unwrap();
    assert_eq!(first_crossfade(&event).shape, CurveShape::Log);
}

#[test]
fn adding_takes_the_parameters_range_and_removing_leaves_the_rest_of_the_document() {
    let base = authored(EVENT, |event| *event = blended(vec![None, None]));
    let added = authored(&base, |event| add_crossfade(event, 0, "").unwrap());
    assert!(added.starts_with("# Authored by hand.\n"), "{added}");
    let event = parse(&added);
    event.validate().unwrap();
    assert_eq!(
        first_crossfade(&event),
        crossfade(0.0, 1.0, 0.0, 0.0, CurveShape::Linear)
    );

    let removed = authored(&added, |event| remove_crossfade(event, 0).unwrap());
    assert_eq!(parse(&removed), parse(&base));
    assert!(!removed.contains("crossfade"), "{removed}");

    let open = authored(&base, |event| add_crossfade(event, 1, "Distance").unwrap());
    let event = parse(&open);
    event.validate().unwrap();
    let Instrument::Layered { layers } = &event.instrument else {
        panic!("the event is layered");
    };
    let fade = layers[1].crossfade.as_ref().unwrap();
    assert_eq!(
        (fade.parameter.as_str(), fade.start, fade.end),
        ("Distance", 0.0, 100.0)
    );

    let mut unnamed = parse(EVENT);
    unnamed.instrument = Instrument::Layered {
        layers: vec![EventLayer::default()],
    };
    let reason = add_crossfade(&mut unnamed, 0, " ").unwrap_err();
    assert!(reason.contains("Name the parameter"), "{reason}");
}

#[test]
fn the_axis_is_what_the_parameter_can_be() {
    let mut event = parse(EVENT);
    event.parameters.push(parameter(
        "floor",
        ParameterKind::Discrete {
            min: -2,
            max: 5,
            default: 0,
        },
    ));
    event.parameters.push(parameter(
        "surface",
        ParameterKind::Labeled {
            labels: vec!["wood".to_owned(), "stone".to_owned(), "snow".to_owned()],
            default: 0,
        },
    ));
    let range = |name| parameter_axis(&event, name).range;
    assert_eq!(range("floor"), [-2.0, 5.0]);
    assert_eq!(range("surface"), [0.0, 2.0]);
    assert_eq!(range("Direction"), [-180.0, 180.0]);
    assert_eq!(range("Speed"), [0.0, 100.0]);
    assert_eq!(range("nothing"), [0.0, 1.0]);
}

//! `wheel` reaches the element under the pointer before any box scrolls by
//! the report, in the web's sign and the report's own unit.

use super::*;
use acacia_ui_api::{UIActionWheel, UIWheelDeltaMode};
use acacia_window::{WindowInputFrames, WindowWheel, WindowWheelPhase, WindowWheelUnit};

const WHEEL: (UIEventId, UIEventPhase) = (UIEventId::Wheel, UIEventPhase::End);

const DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#scroller { position: absolute; left: 0; top: 0; width: 100px; height: 100px; overflow-y: scroll; }
#tall { width: 80px; height: 400px; }
#flat { position: absolute; left: 120px; top: 0; width: 60px; height: 60px; }
</style></head><body><div id="scroller"><div id="tall"></div></div><div id="flat"></div></body></html>"#;

const ON_TALL: [f32; 2] = [40.0, 40.0];
const ON_FLAT: [f32; 2] = [150.0, 30.0];

/// Turn `wheel` over `at` with `keys` held, and route the frame.
fn turn(world: &mut World, at: [f32; 2], keys: &[&str], wheel: WindowWheel) {
    {
        let mut frames = world.resource_mut::<WindowInputFrames>();
        frames.begin_frame();
        frames.drive_pointer(PRIMARY_WINDOW_ID, at, &[]);
        frames.drive_wheel(PRIMARY_WINDOW_ID, wheel);
    }
    window_keys(world, PRIMARY_WINDOW_ID, keys);
    route_frame(world);
}

/// A report of `delta` pixels that carries no gesture of its own.
fn pixels(delta: [f32; 2]) -> WindowWheel {
    WindowWheel {
        unit: WindowWheelUnit::Pixels,
        phase: WindowWheelPhase::Cancelled,
        delta,
    }
}

/// This frame's `wheel`s: where each went and what it said.
fn wheels(world: &World) -> Vec<(Entity, UIActionWheel)> {
    world
        .resource::<acacia_events::EngineEventQueue>()
        .current_frame_ui_actions()
        .iter()
        .filter(|record| record.event.what() == WHEEL)
        .map(|record| match record.event.payload.data() {
            UIActionPayloadData::Wheel(wheel) => (record.node, *wheel),
            other => panic!("wheel carries a wheel, got {other:?}"),
        })
        .collect()
}

fn deltas(world: &World) -> Vec<(Entity, [f32; 2], UIWheelDeltaMode)> {
    wheels(world)
        .into_iter()
        .map(|(node, wheel)| (node, [wheel.delta_x, wheel.delta_y], wheel.delta_mode))
        .collect()
}

#[test]
fn a_wheel_reaches_what_it_turned_over_before_the_box_scrolls() {
    let (mut world, entity) = input_canvas(DOC, 200, 100);
    let (scroller, tall) = (
        node_index(&world, entity, "#scroller"),
        node_index(&world, entity, "#tall"),
    );
    turn(&mut world, ON_TALL, &[], pixels([0.0, -20.0]));
    assert_eq!(
        deltas(&world),
        [(tall, [0.0, 20.0], UIWheelDeltaMode::Pixel)],
        "a wheel that scrolls down reports a positive deltaY"
    );
    let (_, wheel) = wheels(&world)[0];
    assert_eq!([wheel.facts.window_x, wheel.facts.window_y], ON_TALL);
    assert_eq!(frame_scrolls(&world), [(scroller, [0.0, 20.0])]);
    let kinds = frame_kinds(&world);
    let reported = kinds.iter().position(|kind| *kind == WHEEL).unwrap();
    let scrolled = kinds
        .iter()
        .position(|kind| *kind == (UIEventId::Scroll, UIEventPhase::Update))
        .unwrap();
    assert!(reported < scrolled, "{kinds:?}");
}

#[test]
fn a_wheel_over_nothing_that_scrolls_still_reports_in_its_own_unit() {
    let (mut world, entity) = input_canvas(DOC, 200, 100);
    let flat = node_index(&world, entity, "#flat");
    let notch = WindowWheel {
        unit: WindowWheelUnit::Lines,
        phase: WindowWheelPhase::Moved,
        delta: [1.0, -1.0],
    };
    turn(&mut world, ON_FLAT, &[], notch);
    assert_eq!(deltas(&world), [(flat, [-1.0, 1.0], UIWheelDeltaMode::Line)]);
    assert!(frame_scrolls(&world).is_empty());
}

#[test]
fn a_report_that_moves_nothing_is_no_wheel() {
    let (mut world, _) = input_canvas(DOC, 200, 100);
    let start = WindowWheel {
        unit: WindowWheelUnit::Pixels,
        phase: WindowWheelPhase::Started,
        delta: [0.0, 0.0],
    };
    turn(&mut world, ON_TALL, &[], start);
    assert!(wheels(&world).is_empty(), "{:?}", frame_kinds(&world));
}

#[test]
fn shift_turns_the_wheel_across_everywhere_but_macos() {
    let (mut world, entity) = input_canvas(DOC, 200, 100);
    let flat = node_index(&world, entity, "#flat");
    hold_keys(&mut world, &["ShiftLeft"]);
    turn(&mut world, ON_FLAT, &["ShiftLeft"], pixels([0.0, -20.0]));
    let across = if cfg!(target_os = "macos") {
        [0.0, 20.0]
    } else {
        [20.0, 0.0]
    };
    assert_eq!(deltas(&world), [(flat, across, UIWheelDeltaMode::Pixel)]);
}

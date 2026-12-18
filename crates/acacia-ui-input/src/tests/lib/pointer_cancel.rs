//! A press that ends without a release: the platform cancels it, or a pan or
//! pinch takes it over. Either way the element it pressed hears
//! `pointercancel` in place of `pointerup`, and nothing a release completes
//! follows: no click, drop or committed `change` (Pointer Events Level 3
//! §5.2.7).

use super::*;
use acacia_ui_style::PseudoState;
use acacia_window::{PointerButton, PointerId, PointerKind, WindowEvent, WindowEventKind, WindowInputFrames};

const CANCEL: (UIEventId, UIEventPhase) = (UIEventId::Press, UIEventPhase::Cancel);

fn report(world: &mut World, kind: WindowEventKind) {
    world.resource_mut::<WindowInputFrames>().ingest(&WindowEvent {
        id: PRIMARY_WINDOW_ID,
        kind,
    });
}

fn pointer_id(kind: PointerKind) -> PointerId {
    if kind == PointerKind::Mouse {
        PointerId::MOUSE
    } else {
        PointerId(17)
    }
}

/// Route a frame in which the `kind` pointer reached `position` and pressed
/// or let go there.
fn press(world: &mut World, kind: PointerKind, position: [f32; 2], pressed: bool) {
    world.resource_mut::<WindowInputFrames>().begin_frame();
    let pointer = pointer_id(kind);
    report(
        world,
        WindowEventKind::PointerMoved {
            pointer,
            kind,
            x: position[0],
            y: position[1],
            pressure: Some(0.5),
        },
    );
    report(
        world,
        WindowEventKind::PointerButton {
            pointer,
            kind,
            button: PointerButton::Left,
            pressed,
        },
    );
    route_frame(world);
}

/// Route a frame in which the platform cancelled the `kind` pointer's press.
fn cancel(world: &mut World, kind: PointerKind) {
    world.resource_mut::<WindowInputFrames>().begin_frame();
    report(
        world,
        WindowEventKind::PointerCancel {
            pointer: pointer_id(kind),
            kind,
        },
    );
    route_frame(world);
}

/// That this frame released nothing and completed nothing a release does.
fn nothing_released(world: &World, case: &str) {
    let kinds = frame_kinds(world);
    assert!(
        kinds.iter().all(|kind| !matches!(
            kind,
            (UIEventId::Press, UIEventPhase::End)
                | (UIEventId::Click, UIEventPhase::End)
                | (UIEventId::Command, UIEventPhase::End)
                | (UIEventId::Change, UIEventPhase::End)
                | (UIEventId::DragOver, UIEventPhase::End)
                | (UIEventId::Drag, UIEventPhase::End)
        )),
        "{case}: a cancelled press releases nothing, got {kinds:?}"
    );
}

fn pressed(world: &World, entity: acacia_core::Entity, node: u32) -> bool {
    canvas(world, entity)
        .view()
        .live_node(node)
        .unwrap()
        .state()
        .pseudo_state
        .contains(PseudoState::ACTIVE)
}

#[test]
fn a_cancelled_press_reports_pointercancel_and_neither_releases_nor_clicks() {
    let doc = POINTER_TARGET_DOC.replace(
        "<div id=\"target\"></div>",
        "<button id=\"target\" command=\"--activate\"></button>",
    );
    for kind in [PointerKind::Mouse, PointerKind::Touch, PointerKind::Pen] {
        let case = format!("{kind:?}");
        let (mut world, entity) = input_canvas(&doc, 200, 200);
        let target = node_index(&world, entity, "#target");
        press(&mut world, kind, [8.0, 8.0], true);
        assert!(pressed(&world, entity, target), "{case}");

        cancel(&mut world, kind);
        assert_eq!(addressed(&world, CANCEL), [(entity, target)], "{case}");
        nothing_released(&world, &case);
        assert!(!pressed(&world, entity, target), "{case}: nothing stays pressed");
        assert_eq!(
            world
                .resource::<crate::UIPointerCapture>()
                .bound_on(PRIMARY_WINDOW_ID)
                .count(),
            0,
            "{case}: the press let go of its element"
        );

        // The next press is a press like any other.
        press(&mut world, kind, [8.0, 8.0], true);
        press(&mut world, kind, [8.0, 8.0], false);
        assert_eq!(
            addressed(&world, (UIEventId::Command, UIEventPhase::End)).len(),
            1,
            "{case}: got {:?}",
            frame_kinds(&world)
        );
        assert!(addressed(&world, CANCEL).is_empty(), "{case}");
    }
}

#[test]
fn a_press_left_outside_a_window_that_lost_focus_is_cancelled_not_released() {
    let doc = POINTER_TARGET_DOC.replace(
        "<div id=\"target\"></div>",
        "<button id=\"target\" command=\"--activate\"></button>",
    );
    let (mut world, entity) = input_canvas(&doc, 200, 200);
    let target = node_index(&world, entity, "#target");
    press(&mut world, PointerKind::Mouse, [8.0, 8.0], true);

    world.resource_mut::<WindowInputFrames>().begin_frame();
    report(&mut world, WindowEventKind::Focused(false));
    report(
        &mut world,
        WindowEventKind::PointerLeft {
            pointer: PointerId::MOUSE,
            ends_press: false,
        },
    );
    route_frame(&mut world);
    assert_eq!(addressed(&world, CANCEL), [(entity, target)]);
    nothing_released(&world, "outside a window that lost focus");
}

#[test]
fn a_cancelled_slider_drag_keeps_its_value_uncommitted() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 200px; height: 100px; }
#s { width: 160px; height: 24px; }
</style></head><body><input id="s" type="range" min="0" max="100" value="0"></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 100);
    let slider = node_index(&world, entity, "#s");
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [80.0, 12.0], &["LeftButton"]);
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [120.0, 12.0], &["LeftButton"]);
    assert_eq!(
        addressed(&world, (UIEventId::Input, UIEventPhase::End)),
        [(entity, slider)]
    );
    let dragged = controls::control_value(canvas(&world, entity).view(), slider);

    cancel(&mut world, PointerKind::Mouse);
    assert_eq!(addressed(&world, CANCEL), [(entity, slider)]);
    nothing_released(&world, "a slider drag");
    assert_eq!(
        controls::control_value(canvas(&world, entity).view(), slider),
        dragged,
        "the slider keeps the value the drag reached"
    );
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [120.0, 12.0], &[]);
    assert!(addressed_change(&world, UIPropertyId::VALUE).is_empty());
}

#[test]
fn a_cancelled_split_drag_commits_no_change() {
    let (mut world, entity) = navigation_world(concat!(
        r#"<!DOCTYPE html><html><head><style>
html, body { width: 100%; height: 100%; margin: 0; padding: 0; }
acacia-split-view { width: 200px; height: 80px; }
#first { min-width: 60px; max-width: 120px; }
#second { min-width: 80px; }
</style></head><body><acacia-split-view id="split" value="0.5">"#,
        r#"<div id="first"></div><div id="second"></div></acacia-split-view></body></html>"#,
    ));
    let split = node_index(&world, entity, "#split");
    let x = 97.0 + controls::split::THICKNESS / 2.0;
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [x, 40.0], &["LeftButton"]);
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [x + 10.0, 40.0], &["LeftButton"]);
    assert_eq!(
        addressed(&world, (UIEventId::Input, UIEventPhase::End)),
        [(entity, split)]
    );

    cancel(&mut world, PointerKind::Mouse);
    nothing_released(&world, "a split drag");
    assert!(addressed_change(&world, UIPropertyId::VALUE).is_empty());
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [x + 10.0, 40.0], &[]);
    assert!(addressed_change(&world, UIPropertyId::VALUE).is_empty());
}

#[test]
fn a_cancelled_carry_cancels_the_drag_and_drops_nothing() {
    let (mut world, entity) = input_canvas(DRAG_DOC, 200, 200);
    let source = node_index(&world, entity, "#source");
    let target = node_index(&world, entity, "#target");
    start_drag(&mut world);
    drag_frame(&mut world, [130.0, 30.0], true);

    cancel(&mut world, PointerKind::Mouse);
    nothing_released(&world, "a drag");
    assert_eq!(
        drag_action(&world, (UIEventId::DragOver, UIEventPhase::Cancel)).0,
        target
    );
    assert_eq!(drag_action(&world, (UIEventId::Drag, UIEventPhase::Cancel)).0, source);
    assert_eq!(addressed(&world, CANCEL), [(entity, source)]);
}

#[test]
fn a_pan_takes_its_press_over_and_its_lift_releases_nothing() {
    let (mut world, entity) = gesture_canvas("", "");
    let surface = node_index(&world, entity, "#surface");
    drive_contacts(&mut world, &[(1, [120.0, 20.0], true)]);
    route_frame(&mut world);
    assert!(pressed(&world, entity, surface));

    drive_contacts(&mut world, &[(1, [120.0, 60.0], true)]);
    route_frame(&mut world);
    let kinds = frame_kinds(&world);
    let cancel_at = kinds.iter().position(|kind| *kind == CANCEL);
    let pan_at = kinds
        .iter()
        .position(|kind| *kind == (UIEventId::Pan, UIEventPhase::Start));
    assert!(
        matches!((cancel_at, pan_at), (Some(cancel_at), Some(pan_at)) if cancel_at < pan_at),
        "the press is cancelled before the pan starts, got {kinds:?}"
    );
    assert_eq!(addressed(&world, CANCEL), [(entity, surface)]);
    assert!(!pressed(&world, entity, surface), "the pan holds nothing pressed");

    drive_contacts(&mut world, &[(1, [120.0, 60.0], false)]);
    route_frame(&mut world);
    let kinds = frame_kinds(&world);
    assert!(kinds.contains(&(UIEventId::Pan, UIEventPhase::End)), "got {kinds:?}");
    assert!(
        !kinds.contains(&(UIEventId::Press, UIEventPhase::End)) && !kinds.contains(&CANCEL),
        "the press already ended, got {kinds:?}"
    );
}

#[test]
fn a_cancelled_pan_ends_cancelled() {
    let (mut world, _) = gesture_canvas("", "");
    drive_contacts(&mut world, &[(1, [120.0, 20.0], true)]);
    route_frame(&mut world);
    drive_contacts(&mut world, &[(1, [120.0, 60.0], true)]);
    route_frame(&mut world);

    world.resource_mut::<WindowInputFrames>().begin_frame();
    report(
        &mut world,
        WindowEventKind::PointerCancel {
            pointer: PointerId(1),
            kind: PointerKind::Touch,
        },
    );
    route_frame(&mut world);
    let kinds = frame_kinds(&world);
    assert!(kinds.contains(&(UIEventId::Pan, UIEventPhase::Cancel)), "got {kinds:?}");
    assert!(!kinds.contains(&(UIEventId::Pan, UIEventPhase::End)), "got {kinds:?}");
}

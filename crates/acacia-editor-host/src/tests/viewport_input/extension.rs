use std::cell::RefCell;
use std::rc::Rc;

use super::*;
use crate::render_coordinator::{RenderCoordinator, VisibleRenderers};
use crate::test_support::world_view::{GESTURE_PACKAGE, PointerScript, TestWorldView};
use crate::world_view::extensions::{
    WorldViewGesture, WorldViewPointer, WorldViewPointerOutcome, WorldViewPointerPhase,
};
use acacia_editor::session::EditorSession;

/// A viewport whose extensions answer a pointer with `outcomes`, in order,
/// and what they were offered.
fn viewport(outcomes: Vec<WorldViewPointerOutcome>) -> (TestWorldView, Rc<RefCell<PointerScript>>) {
    let script = Rc::new(RefCell::new(PointerScript {
        outcomes: outcomes.into(),
        seen: Vec::new(),
    }));
    let mut viewport = TestWorldView::new(64, 64);
    viewport.pointer_script = Some(Rc::clone(&script));
    (viewport, script)
}

fn coordinator(viewport: TestWorldView) -> RenderCoordinator {
    RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: Box::new(viewport),
            asset_preview: Box::new(TestWorldView::new(1, 1)),
            game_view: Box::new(TestWorldView::new(1, 1)),
        }),
        0,
    )
}

fn render(outcomes: Vec<WorldViewPointerOutcome>) -> (RenderCoordinator, Rc<RefCell<PointerScript>>) {
    let (viewport, script) = viewport(outcomes);
    (coordinator(viewport), script)
}

fn press(pressed: bool, buffer: [f32; 2]) -> ViewportPointer<'static> {
    ViewportPointer {
        button: "left",
        pressed,
        cancelled: false,
        alt: false,
        additive: false,
        box_select: BoxSelectMode::Replace,
        position: [buffer[0] / 2.0, buffer[1] / 2.0],
        buffer_position: buffer,
    }
}

fn pointer(phase: WorldViewPointerPhase, position: [f32; 2]) -> WorldViewPointer {
    WorldViewPointer { phase, position }
}

#[test]
fn an_extension_that_takes_a_press_holds_the_pointer_through_the_drag_and_release() {
    crate::initialize_editor_registry();
    let (render, script) = render(vec![WorldViewPointerOutcome::Captured; 3]);
    let mut input = ViewportInput::default();
    let mut session = EditorSession::new();

    assert!(
        input
            .pointer_event(&mut session, &render, press(true, [10.0, 20.0]))
            .is_none()
    );
    assert_eq!(input.drag_mode(), Some(DragMode::Extension));
    assert!(
        input
            .move_pointer(&mut session, &render, [15.0, 20.0], [30.0, 40.0])
            .is_none()
    );
    assert_eq!(input.drag_mode(), Some(DragMode::Extension));
    assert!(
        input
            .pointer_event(&mut session, &render, press(false, [50.0, 60.0]))
            .is_none()
    );
    assert_eq!(input.drag_mode(), None);
    assert_eq!(
        script.borrow().seen,
        [
            pointer(WorldViewPointerPhase::Press, [10.0, 20.0]),
            pointer(WorldViewPointerPhase::Drag, [30.0, 40.0]),
            pointer(WorldViewPointerPhase::Release, [50.0, 60.0]),
        ]
    );
}

#[test]
fn a_press_no_extension_takes_goes_on_to_picking_and_the_marquee() {
    crate::initialize_editor_registry();
    let (render, script) = render(Vec::new());
    let mut input = ViewportInput::default();
    let mut session = EditorSession::new();

    input.pointer_event(&mut session, &render, press(true, [10.0, 20.0]));
    assert_eq!(input.drag_mode(), None);
    input.move_pointer(&mut session, &render, [15.0, 20.0], [30.0, 40.0]);
    assert_eq!(input.drag_mode(), Some(DragMode::Box));
    input.pointer_event(&mut session, &render, press(false, [50.0, 60.0]));
    assert_eq!(
        script.borrow().seen,
        [pointer(WorldViewPointerPhase::Press, [10.0, 20.0])]
    );
}

#[test]
fn a_gesture_an_extension_finishes_is_applied_by_its_packages_session_code() {
    crate::initialize_editor_registry();
    let gesture = |n: u32| {
        WorldViewPointerOutcome::Gesture(WorldViewGesture {
            package: GESTURE_PACKAGE,
            payload: serde_json::json!({ "n": n }),
        })
    };
    let (render, _) = render(vec![gesture(1), WorldViewPointerOutcome::Captured, gesture(2)]);
    let mut input = ViewportInput::default();
    let mut session = EditorSession::new();

    let pressed = input.pointer_event(&mut session, &render, press(true, [10.0, 20.0]));
    assert_eq!(pressed.unwrap().message, "applied 1");
    assert!(
        input
            .move_pointer(&mut session, &render, [15.0, 20.0], [30.0, 40.0])
            .is_none()
    );
    let released = input.pointer_event(&mut session, &render, press(false, [50.0, 60.0]));
    assert_eq!(released.unwrap().message, "applied 2");
}

#[test]
fn a_gesture_of_a_package_without_session_code_applies_nothing() {
    crate::initialize_editor_registry();
    let outcome = WorldViewPointerOutcome::Gesture(WorldViewGesture {
        package: "unlinked",
        payload: serde_json::Value::Null,
    });
    let (render, _) = render(vec![outcome]);
    let mut input = ViewportInput::default();
    let mut session = EditorSession::new();

    assert!(
        input
            .pointer_event(&mut session, &render, press(true, [1.0, 1.0]))
            .is_none()
    );
    assert_eq!(input.drag_mode(), Some(DragMode::Extension));
}

#[test]
fn cancelling_a_held_pointer_tells_the_extension_and_ends_the_drag() {
    crate::initialize_editor_registry();
    let (render, script) = render(vec![WorldViewPointerOutcome::Captured]);
    let mut input = ViewportInput::default();
    let mut session = EditorSession::new();

    input.pointer_event(&mut session, &render, press(true, [10.0, 20.0]));
    let cancelled = ViewportPointer {
        cancelled: true,
        ..press(false, [0.0, 0.0])
    };
    assert!(input.pointer_event(&mut session, &render, cancelled).is_none());
    assert_eq!(input.drag_mode(), None);
    assert_eq!(
        script.borrow().seen.last().unwrap().phase,
        WorldViewPointerPhase::Cancel
    );
}

#[test]
fn an_extension_that_takes_a_press_on_empty_space_draws_no_marquee() {
    crate::initialize_editor_registry();
    let (viewport, _) = viewport(vec![WorldViewPointerOutcome::Captured; 3]);
    let marquee = Rc::clone(&viewport.marquee);
    let render = coordinator(viewport);
    let mut input = ViewportInput::default();
    let mut session = EditorSession::new();

    input.pointer_event(&mut session, &render, press(true, [10.0, 20.0]));
    input.move_pointer(&mut session, &render, [30.0, 40.0], [60.0, 80.0]);
    assert_eq!(input.drag_mode(), Some(DragMode::Extension));
    assert_eq!(marquee.get(), None);
    input.pointer_event(&mut session, &render, press(false, [60.0, 80.0]));
    assert_eq!(input.drag_mode(), None);
    assert_eq!(marquee.get(), None);
}

#[test]
fn a_light_handle_under_the_pointer_takes_the_press_before_the_extensions() {
    crate::initialize_editor_registry();
    let (mut viewport, script) = viewport(vec![WorldViewPointerOutcome::Captured]);
    viewport.light_handle = Some(crate::world_view::light_handles::LightEdit {
        node: "lamp".into(),
        component: "PointLight3D",
        field: "range",
        value: 20.0,
    });
    let render = coordinator(viewport);
    let mut input = ViewportInput::default();
    let mut session = EditorSession::new();

    input.pointer_event(&mut session, &render, press(true, [10.0, 20.0]));
    assert_eq!(input.drag_mode(), Some(DragMode::Light));
    assert!(script.borrow().seen.is_empty());
}

#[test]
fn other_buttons_do_nothing_while_an_extension_holds_the_pointer() {
    crate::initialize_editor_registry();
    let (render, script) = render(vec![WorldViewPointerOutcome::Captured; 2]);
    let mut input = ViewportInput::default();
    let mut session = EditorSession::new();

    input.pointer_event(&mut session, &render, press(true, [10.0, 20.0]));
    for pressed in [true, false] {
        let secondary = ViewportPointer {
            button: "right",
            ..press(pressed, [30.0, 40.0])
        };
        assert!(input.pointer_event(&mut session, &render, secondary).is_none());
        assert_eq!(input.drag_mode(), Some(DragMode::Extension));
    }
    input.pointer_event(&mut session, &render, press(false, [50.0, 60.0]));
    assert_eq!(input.drag_mode(), None);
    assert_eq!(
        script.borrow().seen,
        [
            pointer(WorldViewPointerPhase::Press, [10.0, 20.0]),
            pointer(WorldViewPointerPhase::Release, [50.0, 60.0]),
        ]
    );
}

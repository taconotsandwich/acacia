//! The move gizmo an extension places on a point of its own: a press on it
//! drags it before the extensions and the selected node take the press,
//! the pointer hovers it until then, each move reaches its extension, a
//! release applies what the extension makes of it as one undoable edit, and
//! Escape cancels it.

use std::cell::RefCell;
use std::rc::Rc;

use acacia_editor::session::EditorSession;
use acacia_editor::state::{NewNodeParent, NodeDimension};

use super::*;
use crate::render_coordinator::{RenderCoordinator, VisibleRenderers};
use crate::test_support::world_view::{AnchorCall, AnchorScript, NODE_MOVES_PACKAGE, PointerScript, TestWorldView};
use crate::world_view::extensions::{WorldViewGesture, WorldViewPointerOutcome};

/// A viewport whose placed gizmo grabs a press when `grabs`, answering its
/// moves with `outcomes`, and whose extensions take every press.
struct Placed {
    render: RenderCoordinator,
    anchor: Rc<RefCell<AnchorScript>>,
    pointer: Rc<RefCell<PointerScript>>,
}

fn placed(grabs: bool, outcomes: Vec<WorldViewPointerOutcome>) -> Placed {
    let anchor = Rc::new(RefCell::new(AnchorScript {
        grabs,
        outcomes: outcomes.into(),
        seen: Vec::new(),
    }));
    let pointer = Rc::new(RefCell::new(PointerScript {
        outcomes: vec![WorldViewPointerOutcome::Captured; 3].into(),
        seen: Vec::new(),
    }));
    let mut viewport = TestWorldView::new(64, 64);
    viewport.anchor_script = Some(Rc::clone(&anchor));
    viewport.pointer_script = Some(Rc::clone(&pointer));
    let render = RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: Box::new(viewport),
            asset_preview: Box::new(TestWorldView::new(1, 1)),
            game_view: Box::new(TestWorldView::new(1, 1)),
        }),
        0,
    );
    Placed {
        render,
        anchor,
        pointer,
    }
}

impl Placed {
    fn seen(&self) -> Vec<AnchorCall> {
        self.anchor.borrow().seen.clone()
    }
}

fn press(pressed: bool, buffer: [f32; 2]) -> ViewportPointer<'static> {
    ViewportPointer {
        button: "left",
        pressed,
        cancelled: false,
        alt: false,
        additive: false,
        box_select: BoxSelectMode::Replace,
        position: buffer,
        buffer_position: buffer,
    }
}

/// A session holding one 3D node at the origin, and its id.
fn node_session() -> (EditorSession, String) {
    let mut session = EditorSession::new();
    assert!(session.new_world(None).is_success());
    let (result, node) =
        session.create_node_with_options(Some("Hero"), NewNodeParent::TopLevel, None, NodeDimension::D3);
    assert!(result.is_success(), "{}", result.message);
    (session, node.expect("a node"))
}

fn position(session: &EditorSession, node: &str) -> [f32; 3] {
    let nodes = session.snapshot().nodes;
    let node = nodes.iter().find(|candidate| candidate.id == node).expect("the node");
    node.transform_3d_shape().expect("a 3D transform").0
}

#[test]
fn a_press_on_the_placed_gizmo_drags_it_before_the_extensions_and_the_node_see_the_press() {
    crate::initialize_editor_registry();
    let view = placed(true, Vec::new());
    let (mut session, node) = node_session();
    session.select_viewport_pick(Some(&node), false);
    let mut input = ViewportInput::default();

    assert!(
        input
            .pointer_event(&mut session, &view.render, press(true, [10.0, 20.0]))
            .is_none()
    );
    assert_eq!(input.drag_mode(), Some(DragMode::Anchor));
    assert_eq!(view.seen(), [AnchorCall::Grab([10.0, 20.0])]);
    assert!(
        view.pointer.borrow().seen.is_empty(),
        "the extensions never see the press"
    );
}

#[test]
fn a_press_off_the_placed_gizmo_goes_on_to_the_extensions() {
    crate::initialize_editor_registry();
    let view = placed(false, Vec::new());
    let mut session = EditorSession::new();
    let mut input = ViewportInput::default();

    input.pointer_event(&mut session, &view.render, press(true, [10.0, 20.0]));
    assert_eq!(input.drag_mode(), Some(DragMode::Extension));
    assert_eq!(view.seen(), [AnchorCall::Grab([10.0, 20.0])]);
    assert_eq!(view.pointer.borrow().seen.len(), 1);
}

#[test]
fn the_pointer_hovers_the_placed_gizmo_until_a_press_grabs_it_and_then_drags_it() {
    crate::initialize_editor_registry();
    let gesture = WorldViewPointerOutcome::Gesture(WorldViewGesture {
        package: crate::test_support::world_view::GESTURE_PACKAGE,
        payload: serde_json::json!({ "n": 7 }),
    });
    let view = placed(true, vec![WorldViewPointerOutcome::Captured, gesture]);
    let mut session = EditorSession::new();
    let mut input = ViewportInput::default();

    input.move_pointer(&mut session, &view.render, [5.0, 5.0], [5.0, 5.0]);
    input.pointer_event(&mut session, &view.render, press(true, [10.0, 20.0]));
    assert!(
        input
            .move_pointer(&mut session, &view.render, [30.0, 40.0], [30.0, 40.0])
            .is_none()
    );
    assert_eq!(input.camera_motion(35.0, 40.0), None, "a gizmo drag moves no camera");
    for pressed in [true, false] {
        let secondary = ViewportPointer {
            button: "right",
            ..press(pressed, [31.0, 41.0])
        };
        assert!(input.pointer_event(&mut session, &view.render, secondary).is_none());
        assert_eq!(input.drag_mode(), Some(DragMode::Anchor));
    }
    let applied = input.move_pointer(&mut session, &view.render, [50.0, 60.0], [50.0, 60.0]);
    assert_eq!(applied.expect("the gesture applies").message, "applied 7");
    assert_eq!(
        view.seen(),
        [
            AnchorCall::Hover([5.0, 5.0]),
            AnchorCall::Grab([10.0, 20.0]),
            AnchorCall::DragTo([30.0, 40.0]),
            AnchorCall::DragTo([50.0, 60.0]),
        ]
    );
}

#[test]
fn releasing_the_placed_gizmo_applies_its_extensions_edit_as_one_undo_step() {
    crate::initialize_editor_registry();
    let (mut session, node) = node_session();
    let moved = WorldViewPointerOutcome::Gesture(WorldViewGesture {
        package: NODE_MOVES_PACKAGE,
        payload: serde_json::json!({ "node": node, "position": [1.0, 2.0, 3.0] }),
    });
    let view = placed(true, vec![WorldViewPointerOutcome::Captured, moved]);
    let mut input = ViewportInput::default();

    input.pointer_event(&mut session, &view.render, press(true, [10.0, 20.0]));
    input.move_pointer(&mut session, &view.render, [30.0, 40.0], [30.0, 40.0]);
    assert_eq!(position(&session, &node), [0.0; 3], "a drag edits nothing");
    let result = input
        .pointer_event(&mut session, &view.render, press(false, [30.0, 40.0]))
        .expect("the release applies the extension's edit");
    assert!(result.is_success(), "{}", result.message);
    assert_eq!(input.drag_mode(), None);
    assert_eq!(view.seen().last(), Some(&AnchorCall::End { keep: true }));
    assert_eq!(position(&session, &node), [1.0, 2.0, 3.0]);

    assert!(session.undo().is_success());
    assert_eq!(
        position(&session, &node),
        [0.0; 3],
        "one undo takes the whole drag back"
    );
}

#[test]
fn escape_cancels_the_placed_gizmo_and_applies_nothing_its_extension_answers() {
    crate::initialize_editor_registry();
    let (mut session, node) = node_session();
    let moved = WorldViewPointerOutcome::Gesture(WorldViewGesture {
        package: NODE_MOVES_PACKAGE,
        payload: serde_json::json!({ "node": node, "position": [1.0, 2.0, 3.0] }),
    });
    let view = placed(true, vec![WorldViewPointerOutcome::Captured, moved]);
    let mut input = ViewportInput::default();

    input.pointer_event(&mut session, &view.render, press(true, [10.0, 20.0]));
    input.move_pointer(&mut session, &view.render, [30.0, 40.0], [30.0, 40.0]);
    let escape = ViewportPointer {
        cancelled: true,
        ..press(false, [0.0, 0.0])
    };
    assert!(input.pointer_event(&mut session, &view.render, escape).is_none());
    assert_eq!(input.drag_mode(), None);
    assert_eq!(view.seen().last(), Some(&AnchorCall::End { keep: false }));
    assert_eq!(
        position(&session, &node),
        [0.0; 3],
        "the extension's answer is not applied"
    );
}

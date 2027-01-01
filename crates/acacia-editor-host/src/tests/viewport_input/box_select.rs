//! A left drag from empty space, or any left drag with the Select tool,
//! draws a marquee; its release selects the nodes it meets through the host
//! selection, as a hierarchy multi-select does. Escape drops it and keeps
//! the selection.

use acacia_core::engine::ToScript;
use acacia_core::{Rect, Vector2};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use acacia_editor::dock::controller::DockState;
use acacia_editor::session::EditorSession;
use acacia_editor::state::NodeDimension;
use acacia_editor_protocol::viewport::ToolModifiers;

use super::*;
use crate::editor_services::{EditorServiceInputs, EditorServices};
use crate::render_coordinator::{RenderCoordinator, VisibleRenderers};
use crate::test_support::world_view::TestWorldView;
use crate::world_view::WorldViews;

/// A session holding the nodes A, B and C with nothing selected, and their
/// ids.
fn session() -> (EditorSession, [String; 3]) {
    let mut session = EditorSession::new();
    assert!(session.new_world(None).is_success());
    session.set_component_manifest(crate::test_support::builtin_manifest_with_camera_3d());
    let ids = ["A", "B", "C"].map(|name| {
        let (result, id) = session.create_node_with_preset(name, &[], NodeDimension::D3);
        assert!(result.is_success(), "{}", result.message);
        id.unwrap()
    });
    assert!(session.select_nodes(&[]).is_success());
    (session, ids)
}

/// A viewport that shows A at (10, 10), B at (20, 10) and C at (40, 40), and
/// picks `picked` anywhere.
fn viewport(nodes: &[String; 3], picked: Option<&str>) -> TestWorldView {
    let mut viewport = TestWorldView::new(64, 64);
    viewport.node_points = vec![
        (nodes[0].clone(), [10.0, 10.0]),
        (nodes[1].clone(), [20.0, 10.0]),
        (nodes[2].clone(), [40.0, 40.0]),
    ];
    viewport.picked = picked.map(str::to_owned);
    viewport
}

/// The `viewport` of `nodes` behind a render coordinator, and the marquee it
/// shows.
fn render(nodes: &[String; 3], picked: Option<&str>) -> (RenderCoordinator, Rc<Cell<Option<Rect>>>) {
    let viewport = viewport(nodes, picked);
    let marquee = Rc::clone(&viewport.marquee);
    let render = RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: Box::new(viewport),
            asset_preview: Box::new(TestWorldView::new(1, 1)),
            game_view: Box::new(TestWorldView::new(1, 1)),
        }),
        0,
    );
    (render, marquee)
}

/// The live services around `session`, whose World View is the `viewport`
/// of `nodes`, and the marquee it shows: the path the editor's World View
/// pointer and its Escape key take.
fn services(session: EditorSession, nodes: &[String; 3]) -> (Rc<EditorServices>, Rc<Cell<Option<Rect>>>) {
    let viewport = viewport(nodes, None);
    let marquee = Rc::clone(&viewport.marquee);
    let (_, logs) = acacia_console::LogCollector::channel();
    let services = EditorServices::new(EditorServiceInputs {
        session: Rc::new(RefCell::new(session)),
        managed_editor: Rc::default(),
        dock: DockState::new(),
        world_views: Some(WorldViews {
            viewport: Box::new(viewport),
            asset_preview: Box::new(TestWorldView::new(1, 1)),
            game_view: Box::new(TestWorldView::new(1, 1)),
            thumbnails: Box::new(TestWorldView::new(1, 1)),
        }),
        logs,
    })
    .unwrap();
    (Rc::new(services), marquee)
}

fn pointer(pressed: bool, at: [f32; 2], box_select: BoxSelectMode) -> ViewportPointer<'static> {
    ViewportPointer {
        button: "left",
        pressed,
        cancelled: false,
        alt: false,
        additive: false,
        box_select,
        position: at,
        buffer_position: at,
    }
}

/// Drag the left button from `from` to `to` and let go there in `mode`.
fn drag(
    input: &mut ViewportInput,
    session: &mut EditorSession,
    render: &RenderCoordinator,
    [from, to]: [[f32; 2]; 2],
    mode: BoxSelectMode,
) -> Option<acacia_editor::session::EditorCommandResult> {
    assert!(
        input
            .pointer_event(session, render, pointer(true, from, BoxSelectMode::Replace))
            .is_none()
    );
    assert!(input.move_pointer(session, render, to, to).is_none());
    input.pointer_event(session, render, pointer(false, to, mode))
}

/// The selected nodes, sorted, and the active one.
fn selection(session: &EditorSession) -> (Vec<String>, String) {
    let snapshot = session.snapshot();
    let mut nodes = snapshot.selected_node_ids;
    nodes.sort();
    (nodes, snapshot.selected_node_id)
}

fn sorted<const N: usize>(nodes: [&String; N]) -> Vec<String> {
    let mut nodes: Vec<String> = nodes.into_iter().cloned().collect();
    nodes.sort();
    nodes
}

#[test]
fn releasing_another_button_does_not_finish_the_marquee() {
    let (mut session, nodes) = session();
    let (render, marquee) = render(&nodes, None);
    let mut input = ViewportInput::default();
    let mode = BoxSelectMode::Replace;
    let at = [25.0, 25.0];

    input.pointer_event(&mut session, &render, pointer(true, [0.0, 0.0], mode));
    input.move_pointer(&mut session, &render, at, at);
    let right_release = ViewportPointer {
        button: "right",
        ..pointer(false, at, mode)
    };
    assert!(input.pointer_event(&mut session, &render, right_release).is_none());
    assert!(marquee.get().is_some());
    assert!(session.snapshot().selected_node_ids.is_empty());

    let result = input.pointer_event(&mut session, &render, pointer(false, at, mode));
    assert!(result.expect("left release completes the marquee").is_success());
    assert_eq!(selection(&session), (sorted([&nodes[0], &nodes[1]]), nodes[1].clone()));
    assert_eq!(marquee.get(), None);
}

#[test]
fn a_marquee_selects_what_it_meets_shift_adds_and_command_removes() {
    let (mut session, [a, b, c]) = session();
    let (render, marquee) = render(&[a.clone(), b.clone(), c.clone()], None);
    let mut input = ViewportInput::default();

    let result = drag(
        &mut input,
        &mut session,
        &render,
        [[30.0, 30.0], [0.0, 0.0]],
        BoxSelectMode::Replace,
    )
    .expect("a box selection");
    assert!(result.is_success(), "{}", result.message);
    assert_eq!(
        selection(&session),
        (sorted([&a, &b]), b.clone()),
        "the last node met is active"
    );
    assert_eq!(marquee.get(), None, "the release hides the marquee");
    assert_eq!(input.drag_mode(), None);

    drag(
        &mut input,
        &mut session,
        &render,
        [[35.0, 35.0], [50.0, 50.0]],
        BoxSelectMode::Add,
    );
    assert_eq!(
        selection(&session),
        (sorted([&a, &b, &c]), b.clone()),
        "the active node stays active"
    );
    drag(
        &mut input,
        &mut session,
        &render,
        [[5.0, 5.0], [15.0, 15.0]],
        BoxSelectMode::Remove,
    );
    assert_eq!(selection(&session), (sorted([&b, &c]), b.clone()));
    drag(
        &mut input,
        &mut session,
        &render,
        [[15.0, 5.0], [25.0, 15.0]],
        BoxSelectMode::Remove,
    );
    assert_eq!(
        selection(&session),
        (vec![c.clone()], c.clone()),
        "with the active node gone, the last one left is active"
    );
    assert!(
        drag(
            &mut input,
            &mut session,
            &render,
            [[50.0, 0.0], [60.0, 10.0]],
            BoxSelectMode::Add
        )
        .is_none(),
        "a box that changes nothing selects nothing"
    );
}

/// The marquee as the editor's World View drives it: pointer events with the
/// keys held, through the services, and Escape. The selection changes only
/// when the button is released; while the box is drawn, and after Escape
/// drops it, the selection is the one the drag began with.
#[test]
fn a_marquee_from_the_world_pointer_takes_shift_to_add_command_to_remove_and_escape_to_drop() {
    let remove = if cfg!(target_os = "macos") {
        ToolModifiers {
            meta: true,
            ..ToolModifiers::default()
        }
    } else {
        ToolModifiers {
            control: true,
            ..ToolModifiers::default()
        }
    };
    let shift = ToolModifiers {
        shift: true,
        ..ToolModifiers::default()
    };
    let plain = ToolModifiers::default();
    let (session, [a, b, c]) = session();
    let (services, marquee) = services(session, &[a.clone(), b.clone(), c.clone()]);
    let pointer = |phase, at: [f32; 2], modifiers| {
        services.world_pointer(WorldPointer {
            phase,
            button: "left",
            modifiers,
            position: at,
            buffer_position: at,
        })
    };
    let selected = || selection(&services.session().borrow());
    let drag = |[from, to]: [[f32; 2]; 2], modifiers| {
        let before = selected();
        assert!(pointer(WorldPointerPhase::Down, from, modifiers).is_none());
        assert!(pointer(WorldPointerPhase::Move, to, modifiers).is_none());
        assert_eq!(
            marquee.get(),
            Some(Rect::from_min_max(
                glam::Vec2::from(from).to_script(),
                glam::Vec2::from(to).to_script()
            ))
        );
        assert_eq!(selected(), before, "the box selects nothing before its release");
        let result = pointer(WorldPointerPhase::Up, to, modifiers).expect("a box selection");
        assert!(result.is_success(), "{}", result.message);
        assert_eq!(marquee.get(), None);
    };

    drag([[0.0, 0.0], [30.0, 30.0]], plain);
    assert_eq!(
        selected(),
        (sorted([&a, &b]), b.clone()),
        "the box meets A and B, not C"
    );
    drag([[35.0, 35.0], [50.0, 50.0]], shift);
    assert_eq!(selected(), (sorted([&a, &b, &c]), b.clone()), "Shift adds C");
    drag([[5.0, 5.0], [15.0, 15.0]], remove);
    assert_eq!(selected(), (sorted([&b, &c]), b.clone()), "Command removes A");

    assert!(pointer(WorldPointerPhase::Down, [0.0, 0.0], plain).is_none());
    assert!(pointer(WorldPointerPhase::Move, [60.0, 60.0], plain).is_none());
    assert!(marquee.get().is_some());
    assert_eq!(selected(), (sorted([&b, &c]), b.clone()));
    assert!(services.escape_world_view().is_none());
    assert_eq!(marquee.get(), None, "Escape drops the box");
    assert_eq!(services.viewport_input().borrow().drag_mode(), None);
    assert!(pointer(WorldPointerPhase::Up, [60.0, 60.0], plain).is_none());
    assert_eq!(
        selected(),
        (sorted([&b, &c]), b),
        "the selection is the one the dropped box began with"
    );
}

#[test]
fn a_box_selection_undoes_in_one_step() {
    let (mut session, [a, b, c]) = session();
    let (render, _) = render(&[a.clone(), b.clone(), c.clone()], None);
    assert!(session.select_node(&a).is_success());
    let mut input = ViewportInput::default();
    drag(
        &mut input,
        &mut session,
        &render,
        [[15.0, 5.0], [45.0, 45.0]],
        BoxSelectMode::Replace,
    )
    .expect("a box selection");
    assert_eq!(selection(&session), (sorted([&b, &c]), c));
    assert!(session.undo().is_success());
    assert_eq!(selection(&session), (vec![a.clone()], a));
}

#[test]
fn a_plain_marquee_over_nothing_clears_the_selection() {
    let (mut session, [a, b, c]) = session();
    let (render, _) = render(&[a.clone(), b, c], None);
    assert!(session.select_node(&a).is_success());
    let mut input = ViewportInput::default();
    drag(
        &mut input,
        &mut session,
        &render,
        [[50.0, 0.0], [60.0, 10.0]],
        BoxSelectMode::Replace,
    )
    .expect("a box selection");
    assert_eq!(selection(&session), (Vec::new(), String::new()));
}

#[test]
fn the_marquee_shows_once_the_pointer_leaves_the_click_slop() {
    let (mut session, [a, b, c]) = session();
    let (render, marquee) = render(&[a, b, c], None);
    let mut input = ViewportInput::default();
    assert!(
        input
            .pointer_event(
                &mut session,
                &render,
                pointer(true, [10.0, 10.0], BoxSelectMode::Replace)
            )
            .is_none()
    );
    let inside = 10.0 + CLICK_SLOP;
    input.move_pointer(&mut session, &render, [inside, 10.0], [inside, 10.0]);
    assert_eq!(marquee.get(), None);
    assert_eq!(input.drag_mode(), None);
    input.move_pointer(&mut session, &render, [inside + 1.0, 12.0], [inside + 1.0, 12.0]);
    assert_eq!(
        marquee.get(),
        Some(Rect::from_min_max(
            Vector2::new(10.0, 10.0),
            Vector2::new(inside + 1.0, 12.0)
        ))
    );
    assert_eq!(input.drag_mode(), Some(DragMode::Box));
    assert_eq!(input.camera_motion(40.0, 40.0), None, "a box drag moves no camera");
    input.move_pointer(&mut session, &render, [11.0, 11.0], [11.0, 11.0]);
    assert_eq!(
        marquee.get(),
        Some(Rect::from_min_max(Vector2::new(10.0, 10.0), Vector2::new(11.0, 11.0))),
        "back inside the slop the box keeps following the pointer"
    );
}

#[test]
fn a_click_on_empty_space_selects_nothing_until_its_release() {
    let (mut session, [a, b, c]) = session();
    let (render, marquee) = render(&[a.clone(), b, c], None);
    assert!(session.select_node(&a).is_success());
    let mut input = ViewportInput::default();
    assert!(
        input
            .pointer_event(
                &mut session,
                &render,
                pointer(true, [50.0, 0.0], BoxSelectMode::Replace)
            )
            .is_none()
    );
    assert_eq!(selection(&session), (vec![a.clone()], a));
    let near = 50.0 + CLICK_SLOP;
    input.move_pointer(&mut session, &render, [near, 0.0], [near, 0.0]);
    let result = input
        .pointer_event(
            &mut session,
            &render,
            pointer(false, [near, 0.0], BoxSelectMode::Replace),
        )
        .expect("a click");
    assert!(result.is_success(), "{}", result.message);
    assert_eq!(selection(&session), (Vec::new(), String::new()));
    assert_eq!(marquee.get(), None);
}

#[test]
fn escape_drops_the_marquee_and_keeps_the_selection() {
    let (mut session, [a, b, c]) = session();
    let (render, marquee) = render(&[a.clone(), b, c], None);
    assert!(session.select_node(&a).is_success());
    let mut input = ViewportInput::default();
    assert!(
        input
            .pointer_event(&mut session, &render, pointer(true, [0.0, 0.0], BoxSelectMode::Replace))
            .is_none()
    );
    input.move_pointer(&mut session, &render, [50.0, 50.0], [50.0, 50.0]);
    assert!(marquee.get().is_some());

    assert!(input.cancel_interaction(&mut session, &render).is_none());
    assert_eq!(marquee.get(), None);
    assert_eq!(input.drag_mode(), None);
    assert!(
        input
            .pointer_event(
                &mut session,
                &render,
                pointer(false, [50.0, 50.0], BoxSelectMode::Replace)
            )
            .is_none()
    );
    assert_eq!(selection(&session), (vec![a.clone()], a));
}

#[test]
fn a_press_on_a_node_selects_it_at_once_but_the_select_tool_boxes_from_it() {
    let (mut session, [a, b, c]) = session();
    let (render, marquee) = render(&[a.clone(), b.clone(), c], Some(&a));

    assert!(session.activate_tool("move").is_success());
    let mut input = ViewportInput::default();
    let result = input
        .pointer_event(
            &mut session,
            &render,
            pointer(true, [10.0, 10.0], BoxSelectMode::Replace),
        )
        .expect("a pick");
    assert!(result.is_success(), "{}", result.message);
    assert_eq!(selection(&session), (vec![a.clone()], a.clone()));
    input.move_pointer(&mut session, &render, [30.0, 30.0], [30.0, 30.0]);
    assert_eq!(marquee.get(), None, "a drag from a node draws no marquee");
    input.pointer_event(
        &mut session,
        &render,
        pointer(false, [30.0, 30.0], BoxSelectMode::Replace),
    );
    assert_eq!(selection(&session), (vec![a.clone()], a.clone()));

    assert!(session.activate_tool("select").is_success());
    assert!(session.select_nodes(&[]).is_success());
    let result = drag(
        &mut input,
        &mut session,
        &render,
        [[10.0, 10.0], [30.0, 30.0]],
        BoxSelectMode::Replace,
    )
    .expect("a box selection");
    assert!(result.is_success(), "{}", result.message);
    assert_eq!(selection(&session), (sorted([&a, &b]), b));

    assert!(session.select_nodes(&[]).is_success());
    let result = input
        .pointer_event(
            &mut session,
            &render,
            pointer(true, [10.0, 10.0], BoxSelectMode::Replace),
        )
        .map(|_| ());
    assert_eq!(result, None, "the Select tool picks on release");
    input
        .pointer_event(
            &mut session,
            &render,
            pointer(false, [10.0, 10.0], BoxSelectMode::Replace),
        )
        .expect("a click");
    assert_eq!(selection(&session), (vec![a.clone()], a));
}

#[test]
fn command_on_macos_and_control_elsewhere_remove_and_shift_adds() {
    let remove = if cfg!(target_os = "macos") {
        ToolModifiers {
            meta: true,
            ..ToolModifiers::default()
        }
    } else {
        ToolModifiers {
            control: true,
            ..ToolModifiers::default()
        }
    };
    let other = ToolModifiers {
        meta: !remove.meta,
        control: !remove.control,
        ..ToolModifiers::default()
    };
    let shift = ToolModifiers {
        shift: true,
        ..ToolModifiers::default()
    };
    assert_eq!(
        BoxSelectMode::from_modifiers(ToolModifiers::default()),
        BoxSelectMode::Replace
    );
    assert_eq!(BoxSelectMode::from_modifiers(shift), BoxSelectMode::Add);
    assert_eq!(BoxSelectMode::from_modifiers(remove), BoxSelectMode::Remove);
    assert_eq!(BoxSelectMode::from_modifiers(other), BoxSelectMode::Replace);
    assert_eq!(
        BoxSelectMode::from_modifiers(ToolModifiers { shift: true, ..remove }),
        BoxSelectMode::Remove
    );
}

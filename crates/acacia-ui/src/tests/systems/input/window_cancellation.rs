// What losing focus does to the pointer: nothing. Focus loss hands the keyboard
// to another window, and a press held through it stays held, so the capture,
// drag, pan or pinch it drives completes on the release the platform reports
// here, as Slint keeps a press through `set_active(false)`. Only a press that
// is outside the window as well ends there, over nothing.

use super::*;
use acacia_ui_style::PseudoState;
use acacia_window::{
    WindowEvent, WindowEventKind, WindowInputFrames, WindowMouseButton, WindowPointerId,
    WindowPointerKind,
};

fn begin(world: &mut World) {
    world.resource_mut::<WindowInputFrames>().begin_frame();
}

fn report(world: &mut World, window: acacia_window::WindowId, kind: WindowEventKind) {
    world
        .resource_mut::<WindowInputFrames>()
        .ingest(&WindowEvent { id: window, kind });
}

fn pointer_id(kind: WindowPointerKind) -> WindowPointerId {
    if kind == WindowPointerKind::Mouse {
        WindowPointerId::MOUSE
    } else {
        WindowPointerId(17)
    }
}

fn pointer(
    world: &mut World,
    window: acacia_window::WindowId,
    kind: WindowPointerKind,
    pressed: bool,
) {
    let pointer = pointer_id(kind);
    report(
        world,
        window,
        WindowEventKind::PointerMoved {
            pointer,
            kind,
            x: 8.0,
            y: 8.0,
            pressure: Some(0.5),
        },
    );
    report(
        world,
        window,
        WindowEventKind::PointerButton {
            pointer,
            kind,
            button: WindowMouseButton::Left,
            pressed,
        },
    );
}

/// Route a frame in which the primary window lost focus, and got it back in
/// the same frame when `refocus` says so.
fn lose_focus(world: &mut World, refocus: bool) {
    begin(world);
    report(world, PRIMARY_WINDOW_ID, WindowEventKind::Focused(false));
    if refocus {
        report(world, PRIMARY_WINDOW_ID, WindowEventKind::Focused(true));
    }
    route_frame(world);
}

fn button_doc() -> String {
    POINTER_TARGET_DOC.replace(
        "<div id=\"target\"></div>",
        "<button id=\"target\" data-action=\"activate\"></button>",
    )
}

fn bound(world: &World, window: acacia_window::WindowId) -> usize {
    world
        .resource::<crate::systems::UiPointerCapture>()
        .bound_on(window)
        .count()
}

/// The commands this frame published, by the canvas each came from.
fn commands(world: &World) -> Vec<acacia_core::Entity> {
    world
        .resource::<UiActionStream>()
        .current_frame_actions()
        .iter()
        .filter(|record| record.event.what() == (UiEventId::Command, UiEventPhase::End))
        .map(|record| record.canvas)
        .collect()
}

/// That this frame neither completed nor cancelled anything a press drives.
fn nothing_ends(world: &World, case: &str) {
    let kinds = frame_kinds(world);
    assert!(
        kinds.iter().all(|kind| !matches!(
            kind,
            (UiEventId::Click, UiEventPhase::End)
                | (UiEventId::Command, UiEventPhase::End)
                | (UiEventId::DragOver, UiEventPhase::End)
                | (UiEventId::Drag, UiEventPhase::End)
                | (UiEventId::Drag, UiEventPhase::Cancel)
                | (UiEventId::Pan, UiEventPhase::End)
                | (UiEventId::Pan, UiEventPhase::Cancel)
                | (UiEventId::Pinch, UiEventPhase::End)
                | (UiEventId::Pinch, UiEventPhase::Cancel)
        )),
        "{case}: losing focus ends nothing the pointer holds, got {kinds:?}"
    );
}

#[test]
fn a_press_held_through_focus_loss_completes_on_its_release() {
    for kind in [
        WindowPointerKind::Mouse,
        WindowPointerKind::Touch,
        WindowPointerKind::Pen,
    ] {
        for refocus in [false, true] {
            let case = format!("{kind:?}, refocused in the same frame: {refocus}");
            let (mut world, entity) = input_canvas(&button_doc(), 200, 200);
            let target = node_index(&world, entity, "#target");
            pointer(&mut world, PRIMARY_WINDOW_ID, kind, true);
            route_frame(&mut world);
            assert_eq!(bound(&world, PRIMARY_WINDOW_ID), 1, "{case}");

            lose_focus(&mut world, refocus);
            nothing_ends(&world, &case);
            assert_eq!(
                bound(&world, PRIMARY_WINDOW_ID),
                1,
                "{case}: the press keeps the element it landed on"
            );
            assert_eq!(canvas(&world, entity).hovered_node, Some(target), "{case}");
            let pseudo = canvas(&world, entity).nodes[target as usize].pseudo_state;
            assert!(pseudo.contains(PseudoState::HOVER), "{case}");
            assert!(
                pseudo.contains(PseudoState::ACTIVE),
                "{case}: the element stays pressed"
            );
            assert_eq!(
                focused(&world, entity),
                None,
                "{case}: a button takes no focus from a press, as in Slint"
            );

            begin(&mut world);
            pointer(&mut world, PRIMARY_WINDOW_ID, kind, false);
            route_frame(&mut world);
            assert_eq!(
                commands(&world),
                vec![entity],
                "{case}: the release the platform reports here completes the press"
            );
            assert_eq!(bound(&world, PRIMARY_WINDOW_ID), 0, "{case}");
        }
    }
}

#[test]
fn a_drag_held_through_focus_loss_drops_on_its_release() {
    let (mut world, entity) = input_canvas(DRAG_DOC, 200, 200);
    let source = node_index(&world, entity, "#source");
    let target = node_index(&world, entity, "#target");
    start_drag(&mut world);
    drag_frame(&mut world, [130.0, 30.0], true);
    assert!(frame_kinds(&world).contains(&(UiEventId::DragOver, UiEventPhase::Start)));

    lose_focus(&mut world, false);
    nothing_ends(&world, "a drag");
    assert!(matches!(
        canvas(&world, entity).drag,
        acacia_ui_mount::mounted::interaction::DragState::Dragging { .. }
    ));

    drag_frame(&mut world, [130.0, 30.0], false);
    assert_eq!(
        drag_action(&world, (UiEventId::DragOver, UiEventPhase::End)).0,
        target
    );
    assert_eq!(
        drag_action(&world, (UiEventId::Drag, UiEventPhase::End)).0,
        source
    );
}

#[test]
fn a_pan_or_pinch_held_through_focus_loss_ends_when_its_contacts_lift() {
    for pinch in [false, true] {
        let (mut world, _) = gesture_canvas("", "");
        let initial = if pinch {
            vec![(1, [40.0, 40.0], true), (2, [120.0, 120.0], true)]
        } else {
            vec![(1, [120.0, 20.0], true)]
        };
        let moved = if pinch {
            vec![(1, [20.0, 20.0], true), (2, [140.0, 140.0], true)]
        } else {
            vec![(1, [120.0, 60.0], true)]
        };
        drive_contacts(&mut world, &initial);
        route_frame(&mut world);
        drive_contacts(&mut world, &moved);
        route_frame(&mut world);
        let (start, end) = if pinch {
            (
                (UiEventId::Pinch, UiEventPhase::Start),
                (UiEventId::Pinch, UiEventPhase::End),
            )
        } else {
            (
                (UiEventId::Pan, UiEventPhase::Start),
                (UiEventId::Pan, UiEventPhase::End),
            )
        };
        assert!(frame_kinds(&world).contains(&start));

        lose_focus(&mut world, false);
        nothing_ends(&world, &format!("{start:?}"));

        let lifted: Vec<_> = moved
            .iter()
            .map(|&(slot, position, _)| (slot, position, false))
            .collect();
        drive_contacts(&mut world, &lifted);
        route_frame(&mut world);
        assert!(
            frame_kinds(&world).contains(&end),
            "lifting the contacts ends the gesture, got {:?}",
            frame_kinds(&world)
        );
    }
}

#[test]
fn focus_loss_on_one_window_leaves_every_press_held() {
    let doc = button_doc();
    let (mut world, primary, secondary) = two_window_input_world(&doc, &doc);
    for window in [PRIMARY_WINDOW_ID, SECOND_WINDOW] {
        pointer(&mut world, window, WindowPointerKind::Touch, true);
    }
    route_frame(&mut world);

    lose_focus(&mut world, false);
    nothing_ends(&world, "two windows");
    assert_eq!(bound(&world, PRIMARY_WINDOW_ID), 1);
    assert_eq!(bound(&world, SECOND_WINDOW), 1);

    begin(&mut world);
    for window in [PRIMARY_WINDOW_ID, SECOND_WINDOW] {
        pointer(&mut world, window, WindowPointerKind::Touch, false);
    }
    route_frame(&mut world);
    let completed = commands(&world);
    assert!(
        completed.len() == 2 && completed.contains(&primary) && completed.contains(&secondary),
        "each window completes its own press, got {completed:?}"
    );
}

#[test]
fn a_press_outside_a_window_that_lost_focus_ends_over_nothing() {
    for leaves_first in [false, true] {
        let case = format!("left before losing focus: {leaves_first}");
        let (mut world, entity) = input_canvas(&button_doc(), 200, 200);
        let target = node_index(&world, entity, "#target");
        pointer(
            &mut world,
            PRIMARY_WINDOW_ID,
            WindowPointerKind::Mouse,
            true,
        );
        route_frame(&mut world);

        let leave = WindowEventKind::PointerLeft {
            pointer: WindowPointerId::MOUSE,
            ends_press: false,
        };
        let events = if leaves_first {
            [leave, WindowEventKind::Focused(false)]
        } else {
            [WindowEventKind::Focused(false), leave]
        };
        for event in events {
            begin(&mut world);
            report(&mut world, PRIMARY_WINDOW_ID, event);
            route_frame(&mut world);
            assert!(commands(&world).is_empty(), "{case}");
        }
        assert_eq!(
            bound(&world, PRIMARY_WINDOW_ID),
            0,
            "{case}: the platform may never report this release, so it ends here"
        );
        assert_eq!(canvas(&world, entity).hovered_node, None, "{case}");
        let pseudo = canvas(&world, entity).nodes[target as usize].pseudo_state;
        assert!(!pseudo.contains(PseudoState::ACTIVE), "{case}");

        // A release the platform reports late changes nothing, and the next
        // press is a press like any other.
        begin(&mut world);
        pointer(
            &mut world,
            PRIMARY_WINDOW_ID,
            WindowPointerKind::Mouse,
            false,
        );
        route_frame(&mut world);
        assert!(commands(&world).is_empty(), "{case}");
        begin(&mut world);
        pointer(
            &mut world,
            PRIMARY_WINDOW_ID,
            WindowPointerKind::Mouse,
            true,
        );
        route_frame(&mut world);
        begin(&mut world);
        pointer(
            &mut world,
            PRIMARY_WINDOW_ID,
            WindowPointerKind::Mouse,
            false,
        );
        route_frame(&mut world);
        assert_eq!(commands(&world), vec![entity], "{case}");
    }
}

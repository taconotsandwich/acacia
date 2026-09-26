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

fn pointer(
    world: &mut World,
    window: acacia_window::WindowId,
    kind: WindowPointerKind,
    pressed: bool,
) {
    let pointer = if kind == WindowPointerKind::Mouse {
        WindowPointerId::MOUSE
    } else {
        WindowPointerId(17)
    };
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

fn button_doc() -> String {
    POINTER_TARGET_DOC.replace(
        "<div id=\"target\"></div>",
        "<button id=\"target\" data-action=\"activate\"></button>",
    )
}

fn no_completion(world: &World) {
    let kinds = frame_kinds(world);
    assert!(
        kinds.iter().all(|kind| !matches!(
            kind,
            UiActionKind::Click
                | UiActionKind::Tap
                | UiActionKind::Command
                | UiActionKind::Drop
                | UiActionKind::DragEnd
                | UiActionKind::PanEnd
                | UiActionKind::PinchEnd
        )),
        "cancelled input must not complete: {kinds:?}"
    );
}

#[test]
fn window_focus_loss_cancels_presses_and_a_late_release_never_activates() {
    for kind in [
        WindowPointerKind::Mouse,
        WindowPointerKind::Touch,
        WindowPointerKind::Pen,
    ] {
        for refocus_same_frame in [false, true] {
            let (mut world, entity) = input_canvas(&button_doc(), 200, 200);
            let target = node_index(&world, entity, "#target");
            pointer(&mut world, PRIMARY_WINDOW_ID, kind, true);
            route_frame(&mut world);
            assert_eq!(
                world
                    .resource::<crate::systems::UiPointerCapture>()
                    .bound_on(PRIMARY_WINDOW_ID)
                    .count(),
                1
            );
            begin(&mut world);
            report(
                &mut world,
                PRIMARY_WINDOW_ID,
                WindowEventKind::Focused(false),
            );
            if refocus_same_frame {
                report(
                    &mut world,
                    PRIMARY_WINDOW_ID,
                    WindowEventKind::Focused(true),
                );
            }
            route_frame(&mut world);
            no_completion(&world);
            assert_eq!(
                world
                    .resource::<crate::systems::UiPointerCapture>()
                    .bound_on(PRIMARY_WINDOW_ID)
                    .count(),
                0
            );
            // Losing focus is not the pointer leaving: the window keeps the
            // hover it had, as Slint's does, and lets go of the press alone.
            assert_eq!(canvas(&world, entity).hovered_node, Some(target));
            let pseudo = canvas(&world, entity).nodes[target as usize].pseudo_state;
            assert!(pseudo.contains(PseudoState::HOVER), "{kind:?}");
            assert!(!pseudo.contains(PseudoState::ACTIVE), "{kind:?}");
            assert_eq!(focused(&world, entity), Some(target));

            begin(&mut world);
            report(
                &mut world,
                PRIMARY_WINDOW_ID,
                WindowEventKind::Focused(true),
            );
            pointer(&mut world, PRIMARY_WINDOW_ID, kind, false);
            route_frame(&mut world);
            no_completion(&world);
            begin(&mut world);
            pointer(&mut world, PRIMARY_WINDOW_ID, kind, true);
            route_frame(&mut world);
            begin(&mut world);
            pointer(&mut world, PRIMARY_WINDOW_ID, kind, false);
            route_frame(&mut world);
            assert_eq!(
                frame_kinds(&world)
                    .iter()
                    .filter(|&&kind| kind == UiActionKind::Command)
                    .count(),
                1
            );
        }
    }
}

#[test]
fn window_focus_loss_cancels_an_active_drag_without_dropping() {
    let (mut world, entity) = input_canvas(DRAG_DOC, 200, 200);
    let source = node_index(&world, entity, "#source");
    let target = node_index(&world, entity, "#target");
    start_drag(&mut world);
    drag_frame(&mut world, [130.0, 30.0], true);
    assert!(frame_kinds(&world).contains(&UiActionKind::DragEnter));
    begin(&mut world);
    report(
        &mut world,
        PRIMARY_WINDOW_ID,
        WindowEventKind::Focused(false),
    );
    route_frame(&mut world);
    no_completion(&world);
    assert_eq!(drag_action(&world, UiActionKind::DragLeave).0, target);
    assert_eq!(drag_action(&world, UiActionKind::DragCancel).0, source);
    assert!(matches!(
        canvas(&world, entity).drag,
        crate::systems::DragState::Resting
    ));
    begin(&mut world);
    route_frame(&mut world);
    assert!(!frame_kinds(&world).contains(&UiActionKind::DragCancel));
}

#[test]
fn window_focus_loss_cancels_active_pan_and_pinch() {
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
        let (start, cancel) = if pinch {
            (UiActionKind::PinchStart, UiActionKind::PinchCancel)
        } else {
            (UiActionKind::PanStart, UiActionKind::PanCancel)
        };
        assert!(frame_kinds(&world).contains(&start));
        begin(&mut world);
        report(
            &mut world,
            PRIMARY_WINDOW_ID,
            WindowEventKind::Focused(false),
        );
        route_frame(&mut world);
        no_completion(&world);
        assert!(frame_kinds(&world).contains(&cancel));
        begin(&mut world);
        route_frame(&mut world);
        assert!(!frame_kinds(&world).contains(&cancel));
    }
}

#[test]
fn window_focus_loss_leaves_another_windows_press_intact() {
    let doc = button_doc();
    let (mut world, _, secondary) = two_window_input_world(&doc, &doc);
    for window in [PRIMARY_WINDOW_ID, SECOND_WINDOW] {
        pointer(&mut world, window, WindowPointerKind::Touch, true);
    }
    route_frame(&mut world);
    begin(&mut world);
    report(
        &mut world,
        PRIMARY_WINDOW_ID,
        WindowEventKind::Focused(false),
    );
    route_frame(&mut world);
    no_completion(&world);
    let captures = world.resource::<crate::systems::UiPointerCapture>();
    assert_eq!(captures.bound_on(PRIMARY_WINDOW_ID).count(), 0);
    assert_eq!(captures.bound_on(SECOND_WINDOW).count(), 1);
    drop(captures);
    begin(&mut world);
    pointer(&mut world, SECOND_WINDOW, WindowPointerKind::Touch, false);
    route_frame(&mut world);
    let stream = world.resource::<UiActionStream>();
    let commands = stream
        .current_frame_actions()
        .iter()
        .filter(|record| record.event.kind == UiActionKind::Command)
        .collect::<Vec<_>>();
    assert_eq!(commands.len(), 1);
    assert_eq!(commands[0].canvas, secondary);
}

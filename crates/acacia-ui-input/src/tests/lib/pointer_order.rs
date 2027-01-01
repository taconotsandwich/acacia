use super::*;
use acacia_input_core::PointerId;
use acacia_ui_mount::UIActionQueueExt;
use acacia_window::{PointerButton, PointerKind, WindowEvent, WindowEventKind, WindowInputFrames, WindowTextEvent};

fn mouse(world: &mut World, position: [f32; 2], pressed: bool) {
    world.resource_mut::<WindowInputFrames>().drive_pointer(
        PRIMARY_WINDOW_ID,
        position,
        if pressed { &["LeftButton"] } else { &[] },
    );
}

#[test]
fn two_clicks_in_one_frame_activate_twice_in_arrival_order() {
    let (mut world, entity) = input_canvas(TOGGLE_DOC, 200, 200);
    let toggle = node_index(&world, entity, "#t");
    for pressed in [true, false, true, false] {
        mouse(&mut world, [10.0, 10.0], pressed);
    }
    route_frame(&mut world);

    assert!(!canvas(&world, entity).is_checked(&world, toggle));
    let stream = world.resource::<acacia_events::EngineEventQueue>();
    let edges: Vec<_> = stream
        .current_frame_ui_actions()
        .iter()
        .filter(|record| {
            matches!(
                record.event.what(),
                (UIEventId::Press, UIEventPhase::Start)
                    | (UIEventId::Press, UIEventPhase::End)
                    | (UIEventId::Click, UIEventPhase::End)
            )
        })
        .map(|record| (record.node, record.event.what()))
        .collect();
    assert_eq!(
        edges,
        [
            (toggle, (UIEventId::Press, UIEventPhase::Start)),
            (toggle, (UIEventId::Press, UIEventPhase::End)),
            (toggle, (UIEventId::Click, UIEventPhase::End)),
            (toggle, (UIEventId::Press, UIEventPhase::Start)),
            (toggle, (UIEventId::Press, UIEventPhase::End)),
            (toggle, (UIEventId::Click, UIEventPhase::End)),
        ]
    );
    assert!(held_on(&world, PRIMARY_WINDOW_ID).is_empty());
}

#[test]
fn coalesced_clicks_hit_the_position_of_each_edge_at_window_scale() {
    let (mut world, entity) = input_canvas_scaled(TWO_PANELS, 400, 200, 2.0);
    let top = node_index(&world, entity, "#a");
    let bottom = node_index(&world, entity, "#b");
    for position in [[40.0, 40.0], [40.0, 160.0]] {
        mouse(&mut world, position, true);
        mouse(&mut world, position, false);
    }
    route_frame(&mut world);

    assert_eq!(
        addressed(&world, (UIEventId::Click, UIEventPhase::End)),
        vec![(entity, top), (entity, bottom)]
    );
    let stream = world.resource::<acacia_events::EngineEventQueue>();
    let positions: Vec<_> = stream
        .current_frame_ui_actions()
        .iter()
        .filter(|record| record.event.what() == (UIEventId::Click, UIEventPhase::End))
        .map(|record| {
            let facts = pointer_facts(record);
            [facts.window_x, facts.window_y]
        })
        .collect();
    assert_eq!(positions, vec![[20.0, 20.0], [20.0, 80.0]]);
}

#[test]
fn release_then_press_in_one_frame_transfers_capture() {
    let (mut world, entity) = input_canvas(TWO_PANELS, 200, 100);
    let top = node_index(&world, entity, "#a");
    let bottom = node_index(&world, entity, "#b");
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [20.0, 20.0], &["LeftButton"]);
    world.resource_mut::<WindowInputFrames>().begin_frame();
    mouse(&mut world, [20.0, 20.0], false);
    mouse(&mut world, [20.0, 80.0], true);
    route_frame(&mut world);

    assert_eq!(
        addressed(&world, (UIEventId::Press, UIEventPhase::End)),
        vec![(entity, top)]
    );
    assert_eq!(
        addressed(&world, (UIEventId::Press, UIEventPhase::Start)),
        vec![(entity, bottom)]
    );
    assert_eq!(held_on(&world, PRIMARY_WINDOW_ID), vec![(entity, bottom)]);
}

#[test]
fn multiple_pointer_edges_apply_committed_text_once_to_the_final_focus() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; flex-direction: column; }
input { width: 160px; height: 40px; }
</style></head><body><input id="a"></input><input id="b"></input></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 100);
    let top = node_index(&world, entity, "#a");
    let bottom = node_index(&world, entity, "#b");
    for position in [[20.0, 20.0], [20.0, 60.0]] {
        mouse(&mut world, position, true);
        mouse(&mut world, position, false);
    }
    window_text(&mut world, PRIMARY_WINDOW_ID, WindowTextEvent::Committed("once".into()));
    route_frame(&mut world);
    assert_eq!(canvas(&world, entity).direct_text_content(&world, top), None);
    assert_eq!(
        canvas(&world, entity).direct_text_content(&world, bottom).as_deref(),
        Some("once")
    );
}

#[test]
fn quick_touch_and_pen_taps_keep_identity_and_activate_once() {
    for kind in [PointerKind::Touch, PointerKind::Pen] {
        let doc = POINTER_TARGET_DOC.replace(
            "<div id=\"target\"></div>",
            "<button id=\"target\" command=\"--activate\"></button>",
        );
        let (mut world, entity) = input_canvas(&doc, 200, 200);
        let target = node_index(&world, entity, "#target");
        let pointer = PointerId(9);
        let mut frames = world.resource_mut::<WindowInputFrames>();
        frames.ingest(&WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: WindowEventKind::PointerMoved {
                pointer,
                kind,
                x: 8.0,
                y: 8.0,
                pressure: Some(0.5),
            },
        });
        for pressed in [true, false] {
            frames.ingest(&WindowEvent {
                id: PRIMARY_WINDOW_ID,
                kind: WindowEventKind::PointerButton {
                    pointer,
                    kind,
                    button: PointerButton::Left,
                    pressed,
                },
            });
        }
        route_frame(&mut world);
        assert_eq!(
            addressed(&world, (UIEventId::Command, UIEventPhase::End)),
            vec![(entity, target)]
        );
        assert_eq!(
            action_for(&world, (UIEventId::Press, UIEventPhase::End)).1.pointer,
            acacia_ui_api::UIPointerId::new(10)
        );
        assert!(held_on(&world, PRIMARY_WINDOW_ID).is_empty());
    }
}

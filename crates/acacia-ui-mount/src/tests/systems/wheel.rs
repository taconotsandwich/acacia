//! Where a wheel report goes once the box under the pointer has no room for
//! it: on to the box holding that one along each axis the refusing box's
//! `overscroll-behavior` chains, and nowhere along an axis it contains.

use super::*;
use crate::systems::scroll::wheel::{Reach, WheelTurn, turn};
use acacia_window::WindowWheelPhase;

/// The 100x50 viewport of `scroll_canvas` with 300 pixels to scroll across
/// and none down, holding an inner box under `[20, 20]` that scrolls but has
/// nowhere to go, styled by `inner_css`. Answers the inner box.
fn nested(inner_css: &str) -> (World, acacia_core::Entity, u32) {
    let content = format!(
        r#"<div id="wide" style="top: 0; width: 400px; height: 50px;"></div>
        <div id="inner" style="top: 0; width: 80px; height: 40px; overflow: scroll; {inner_css}"></div>"#
    );
    let (world, entity) = scroll_canvas("", &content);
    let inner = node_index(&world, entity, "#inner");
    (world, entity, inner)
}

/// Turn the wheel once over `node`, as a host that knows no phases reports
/// it, carrying the content by `travel`, and answer the boxes that moved.
fn wheel(
    world: &mut World,
    entity: acacia_core::Entity,
    node: u32,
    travel: [f32; 2],
) -> Vec<(acacia_core::Entity, u32, [f32; 2])> {
    turn(
        world.resource_mut::<UIDocumentStore>(),
        &[Reach {
            canvas: entity,
            node,
            position: [20.0, 20.0],
        }],
        None,
        WheelTurn {
            phase: WindowWheelPhase::Cancelled,
            travel,
        },
        travel,
        0.0,
    )
}

#[test]
fn a_box_that_contains_its_sideways_overscroll_keeps_a_sideways_wheel_to_itself() {
    let (mut world, entity, inner) = nested("overscroll-behavior-x: contain;");
    let moved = wheel(&mut world, entity, inner, [-30.0, 0.0]);
    assert!(moved.is_empty(), "nothing behind the inner box moves: {moved:?}");
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 0.0]);
}

#[test]
fn a_box_that_contains_only_its_vertical_overscroll_hands_a_sideways_wheel_on() {
    let (mut world, entity, inner) = nested("overscroll-behavior-y: contain;");
    let viewport = node_index(&world, entity, "#viewport");
    let moved = wheel(&mut world, entity, inner, [-30.0, 0.0]);
    assert_eq!(
        moved
            .iter()
            .map(|&(canvas, node, _)| (canvas, node))
            .collect::<Vec<_>>(),
        [(entity, viewport)],
        "the box behind takes the wheel"
    );
    assert_eq!(offset_of(&world, entity, "#viewport"), [30.0, 0.0]);
}

#[test]
fn a_wheel_glide_ends_and_settles_at_its_exact_duration() {
    let (mut world, entity) = scroll_canvas(
        "",
        r#"<div id="wide" style="top: 0; width: 400px; height: 50px;"></div>"#,
    );
    let viewport = node_index(&world, entity, "#viewport");
    crate::systems::scroll::wheel::turn(
        world.resource_mut::<UIDocumentStore>(),
        &[Reach {
            canvas: entity,
            node: viewport,
            position: [20.0, 20.0],
        }],
        None,
        WheelTurn {
            phase: WindowWheelPhase::Moved,
            travel: [-30.0, 0.0],
        },
        [-30.0, 0.0],
        0.0,
    );
    let store = world.resource_mut::<UIDocumentStore>();
    let state = store.get_mut(entity).unwrap();
    assert!(crate::systems::scroll::wheel::moving(state, 0.09));
    let first = crate::systems::scroll::wheel::tick(state, 0.09);
    assert_eq!(first.len(), 1);
    crate::systems::scroll::wheel::rest::moved(state, viewport);
    let second = crate::systems::scroll::wheel::tick(state, 0.18);
    assert_eq!(second.len(), 1);
    assert!(!crate::systems::scroll::wheel::moving(state, 0.0));
    assert_eq!(crate::systems::scroll::wheel::rest::settle(state), vec![viewport]);
}

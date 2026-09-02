//! Dense grid placement moves boxes, not the document.
//!
//! `grid-auto-flow: row dense` is the one layout mode that can put a later
//! element visually before an earlier one. Paint and hit testing walk the
//! authored tree, so both must keep running in document order while it does.

use super::tests::{canvas, input_canvas, node_index, node_layout};
use super::*;

/// A three-column grid whose first child is pinned to the last column. Dense
/// packing backfills the second child into the first column, so it is drawn to
/// the left of a sibling authored before it. It is 300px wide in a 100px
/// column, so it also overlaps that sibling and the two compete for the same
/// pointer position.
const DENSE_GRID: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#grid { display: grid; width: 300px;
        grid-template-columns: 100px 100px 100px;
        grid-auto-rows: 50px; grid-auto-flow: row dense; }
#pinned { grid-column: 3; width: 100px; height: 50px; background-color: red; }
#backfilled { width: 300px; height: 50px; background-color: blue; }
</style></head><body><div id="grid">
<div id="pinned"></div><div id="backfilled"></div>
</div></body></html>"#;

fn is_red(color: [f32; 4]) -> bool {
    color[0] > 0.9 && color[2] < 0.1
}

fn is_blue(color: [f32; 4]) -> bool {
    color[2] > 0.9 && color[0] < 0.1
}

#[test]
fn dense_placement_moves_a_box_without_moving_its_paint_or_hit_order() {
    let (mut world, entity) = input_canvas(DENSE_GRID, 400, 200);
    ui_paint_system(&mut world);

    let pinned = node_index(&world, entity, "#pinned");
    let backfilled = node_index(&world, entity, "#backfilled");

    // The premise: dense packing really did move the second child in front of
    // the first one, into the hole the pinned child left in the first column.
    let pinned_box = node_layout(&world, entity, pinned);
    let backfilled_box = node_layout(&world, entity, backfilled);
    assert!(
        (pinned_box.x - 200.0).abs() < 0.01 && (pinned_box.y - 0.0).abs() < 0.01,
        "the pinned child belongs in the third column, got ({}, {})",
        pinned_box.x,
        pinned_box.y
    );
    assert!(
        (backfilled_box.x - 0.0).abs() < 0.01 && (backfilled_box.y - 0.0).abs() < 0.01,
        "dense packing must backfill the second child into the first column, got ({}, {})",
        backfilled_box.x,
        backfilled_box.y
    );

    // Paint order is the authored order, not the placed order: the child that
    // now sits further right is still drawn first, because it is written first.
    let rects = &world.resource::<UiDrawList>().rect_instances;
    let painted: Vec<[f32; 2]> = rects
        .iter()
        .filter(|rect| is_red(rect.color) || is_blue(rect.color))
        .map(|rect| rect.position)
        .collect();
    assert_eq!(painted.len(), 2, "both grid items should paint one rect");
    assert!(
        (painted[0][0] - 200.0).abs() < 0.01,
        "the authored-first child must paint first, got x {}",
        painted[0][0]
    );
    assert!(
        (painted[1][0] - 0.0).abs() < 0.01,
        "the backfilled child must paint second, got x {}",
        painted[1][0]
    );

    // Hit testing resolves the overlap the same way: the topmost element is the
    // last one in document order, whichever of the two was placed further left.
    assert_eq!(
        hit_test_canvas_at(&canvas(&world, entity), [250.0, 25.0]),
        Some(backfilled),
        "the authored-last child is on top where the two overlap"
    );
    assert_eq!(
        hit_test_canvas_at(&canvas(&world, entity), [50.0, 25.0]),
        Some(backfilled),
        "where only the backfilled child covers the point, it takes the hit"
    );
}

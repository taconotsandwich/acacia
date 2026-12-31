//! What a point lands on is kept while its canvas stays as it was read, and
//! read again after every change the canvas can have.

use super::*;
use crate::components::UIComputedStyle;
use crate::ecs_dom::collect_pre_order;
use crate::engine::document_from_world;
use crate::systems::geometry::coverage::share_coverage;
use crate::systems::hit_test::PLANNED;
use crate::systems::scroll::bar::WALKED;
use crate::systems::scroll::scroll_to;
use crate::systems::window_hit::landing::READS;
use crate::systems::window_hit::{UICanvasTarget, UIModalReach, canvas_target_at};
use crate::test_support::systems::keyed::{collection, fill, key, markup};
use crate::test_support::systems::{settle_documents, two_window_input_world, with_canvas_mut};
use crate::{UICollectionChange, UICollectionRecord, apply_presentation_collection_diff};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_paint::UIImageCoverage;

/// A 200 by 100 window: a panel, and a scroller whose two rows are taller
/// than it is.
const PAGE: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#panel { position: absolute; left: 10px; top: 10px; width: 100px; height: 60px; }
#scroller { position: absolute; left: 130px; top: 0; width: 60px; height: 60px; overflow: auto; }
#spacer { width: 60px; height: 40px; }
#inner { width: 60px; height: 60px; }
</style></head><body><div id="panel"></div>
<div id="scroller"><div id="spacer"></div><div id="inner"></div></div></body></html>"#;

/// A picture over a backdrop, hit only where it is at least half opaque.
const PICTURE: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#backdrop { position: absolute; left: 0; top: 0; width: 100px; height: 100px; }
#picture { position: absolute; left: 20px; top: 20px; width: 40px; height: 40px; -acacia-hit-test-alpha: 0.5; }
</style></head><body><div id="backdrop"><img id="picture" src="strip.png"></div></body></html>"#;

/// Two boxes on the same place, the later one over the earlier.
const STACK: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#under, #over { position: absolute; left: 10px; top: 10px; width: 100px; height: 60px; z-index: 1; }
#over { z-index: 2; }
</style></head><body><div id="under"></div><div id="over"></div></body></html>"#;

const ON_PANEL: [f32; 2] = [60.0, 50.0];
const ON_FIRST_ROW: [f32; 2] = [150.0, 20.0];
const ON_BAR: [f32; 2] = [188.0, 50.0];
/// On the clear end of the picture.
const ON_PICTURE: [f32; 2] = [55.0, 40.0];

fn world_of(markup: &str) -> (World, acacia_core::Entity) {
    let (mut world, canvas, _) = two_window_input_world(markup, "<!DOCTYPE html><html><body></body></html>");
    rest(&mut world, canvas);
    READS.set(0);
    PLANNED.set(0);
    WALKED.set(0);
    (world, canvas)
}

/// Bring `canvas` to where a frame leaves it: laid out, its semantic tree
/// derived and every element painted.
fn rest(world: &mut World, canvas: acacia_core::Entity) {
    settle_documents(world);
    with_canvas_mut(world, canvas, |world, state| {
        state.refresh_semantics(world);
        for node in collect_pre_order(world, state.root()) {
            state.clear_dirty(world, node, DirtyFlags::all());
        }
    });
}

fn ask(world: &World, canvas: acacia_core::Entity, at: [f32; 2]) -> Option<UICanvasTarget> {
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).expect("mounted");
    canvas_target_at(world, state, canvas, at, &UIModalReach::default())
}

/// How many landings were read from a canvas since the last call.
fn reads() -> usize {
    READS.replace(0)
}

/// How many times a canvas was planned since the last call.
fn planned() -> usize {
    PLANNED.replace(0)
}

/// How many times a canvas was walked for its scrolling boxes since the last
/// call.
fn walked() -> usize {
    WALKED.replace(0)
}

fn kept(world: &World, canvas: acacia_core::Entity) -> usize {
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).expect("mounted");
    state.landings.lock().expect("no hit test panicked").kept()
}

#[test]
fn a_point_asked_again_on_a_canvas_at_rest_is_not_read_again() {
    let (world, canvas) = world_of(PAGE);
    let panel = node_index(&world, canvas, "#panel");
    let scroller = node_index(&world, canvas, "#scroller");

    for _ in 0..3 {
        assert_eq!(ask(&world, canvas, ON_PANEL), Some(UICanvasTarget::Element(panel)));
    }
    assert_eq!(reads(), 1, "the canvas is read for the first ask only");

    for _ in 0..3 {
        let landed = ask(&world, canvas, ON_BAR);
        assert!(
            matches!(&landed, Some(UICanvasTarget::Scrollbar(bar)) if bar.node == scroller),
            "{landed:?}"
        );
    }
    assert_eq!(reads(), 1, "a bar is kept as a box is");

    assert_eq!(ask(&world, canvas, ON_PANEL), Some(UICanvasTarget::Element(panel)));
    assert_eq!(reads(), 0, "another point asked in between drops nothing");
}

#[test]
fn a_canvas_with_a_mark_waiting_is_read_at_every_ask() {
    let (mut world, canvas) = world_of(PAGE);
    let panel = node_index(&world, canvas, "#panel");
    ask(&world, canvas, ON_PANEL);
    assert_eq!(reads(), 1);

    with_canvas_mut(&mut world, canvas, |world, state| {
        state.mark_local(world, panel, DirtyFlags::PAINT_DIRTY);
    });

    ask(&world, canvas, ON_PANEL);
    ask(&world, canvas, ON_PANEL);
    assert_eq!(reads(), 2, "what the mark stands for may show at any ask");
}

#[test]
fn a_box_scrolled_away_is_not_what_the_point_lands_on_any_more() {
    let (mut world, canvas) = world_of(PAGE);
    let scroller = node_index(&world, canvas, "#scroller");
    let spacer = node_index(&world, canvas, "#spacer");
    let inner = node_index(&world, canvas, "#inner");
    assert_eq!(ask(&world, canvas, ON_FIRST_ROW), Some(UICanvasTarget::Element(spacer)));

    let moved = with_canvas_mut(&mut world, canvas, |world, state| {
        scroll_to(world, state, scroller, [0.0, 40.0])
    });
    assert_eq!(moved, Some([0.0, 40.0]));

    assert_eq!(
        ask(&world, canvas, ON_FIRST_ROW),
        Some(UICanvasTarget::Element(inner)),
        "before any pass has run"
    );
    rest(&mut world, canvas);
    assert_eq!(
        ask(&world, canvas, ON_FIRST_ROW),
        Some(UICanvasTarget::Element(inner)),
        "and after the frame settled"
    );
}

#[test]
fn a_canvas_derived_again_is_read_again_once() {
    let (mut world, canvas) = world_of(PAGE);
    let panel = node_index(&world, canvas, "#panel");
    ask(&world, canvas, ON_PANEL);
    assert_eq!(reads(), 1);

    with_canvas_mut(&mut world, canvas, |world, state| {
        state.mark_local(world, panel, DirtyFlags::PAINT_DIRTY);
    });
    rest(&mut world, canvas);

    ask(&world, canvas, ON_PANEL);
    ask(&world, canvas, ON_PANEL);
    assert_eq!(reads(), 1, "the frame that took the mark left another canvas");
}

#[test]
fn an_opacity_the_compositor_carries_keeps_nothing() {
    let (mut world, canvas) = world_of(PAGE);
    let panel = node_index(&world, canvas, "#panel");
    ask(&world, canvas, ON_PANEL);
    assert_eq!(reads(), 1);

    world
        .get_component_mut::<UIComputedStyle>(panel)
        .expect("styled")
        .compositor_opacity = Some(0.5);

    ask(&world, canvas, ON_PANEL);
    ask(&world, canvas, ON_PANEL);
    assert_eq!(reads(), 2, "it moves without a mark and decides what stacks");
}

#[test]
fn a_canvas_keeps_a_few_points_and_starts_again_past_them() {
    let (world, canvas) = world_of(PAGE);
    let across = |step: usize| [20.0 + step as f32, 50.0];

    for step in 0..8 {
        ask(&world, canvas, across(step));
    }
    assert_eq!((reads(), kept(&world, canvas)), (8, 8));
    ask(&world, canvas, across(0));
    assert_eq!(reads(), 0, "the first of them is still kept");

    ask(&world, canvas, across(8));
    assert_eq!((reads(), kept(&world, canvas)), (1, 1), "the ninth starts again");
}

#[test]
fn a_mask_built_for_an_image_is_read_at_the_next_ask() {
    let (mut world, canvas) = world_of(PICTURE);
    let picture = node_index(&world, canvas, "#picture");
    let backdrop = node_index(&world, canvas, "#backdrop");
    let mut coverage = UIImageCoverage::default();
    let share = |world: &mut World, coverage: &mut UIImageCoverage| {
        let mut store = world.remove_resource::<UIDocumentStore>().expect("installed");
        share_coverage(world, store.iter_mut().map(|(_, state)| state), coverage);
        world.insert_resource(store);
    };

    share(&mut world, &mut coverage);
    assert_eq!(
        ask(&world, canvas, ON_PICTURE),
        Some(UICanvasTarget::Element(picture)),
        "an image without a mask is hit by its box"
    );
    share(&mut world, &mut coverage);
    ask(&world, canvas, ON_PICTURE);
    assert_eq!(reads(), 1, "no mask as before is no change");

    let strip: Vec<u8> = [255, 153, 102, 0]
        .into_iter()
        .flat_map(|alpha| [0, 0, 255, alpha])
        .collect();
    coverage.record_rgba8("strip.png", 4, 1, &strip);
    share(&mut world, &mut coverage);
    assert_eq!(
        ask(&world, canvas, ON_PICTURE),
        Some(UICanvasTarget::Element(backdrop)),
        "the pointer passes through the clear end"
    );
    assert_eq!(reads(), 1);

    share(&mut world, &mut coverage);
    ask(&world, canvas, ON_PICTURE);
    assert_eq!(reads(), 0, "the same mask is no change");
}

#[test]
fn a_pointer_that_travels_over_a_canvas_at_rest_plans_it_once() {
    let (world, canvas) = world_of(PAGE);
    let panel = node_index(&world, canvas, "#panel");

    for step in 0..5 {
        let at = [20.0 + step as f32, 50.0];
        assert_eq!(ask(&world, canvas, at), Some(UICanvasTarget::Element(panel)));
    }
    assert_eq!((reads(), planned()), (5, 1), "every point is read from the one plan");
}

#[test]
fn a_mark_of_any_kind_has_the_canvas_planned_again() {
    for flag in [
        DirtyFlags::STYLE_DIRTY,
        DirtyFlags::LAYOUT_DIRTY,
        DirtyFlags::PAINT_DIRTY,
        DirtyFlags::SEMANTICS_DIRTY,
    ] {
        let (mut world, canvas) = world_of(PAGE);
        let panel = node_index(&world, canvas, "#panel");
        ask(&world, canvas, ON_PANEL);
        assert_eq!(planned(), 1);

        with_canvas_mut(&mut world, canvas, |world, state| {
            state.mark_local(world, panel, flag);
        });
        ask(&world, canvas, [61.0, 50.0]);
        ask(&world, canvas, [62.0, 50.0]);
        assert_eq!(planned(), 2, "what {flag:?} stands for may show at any ask");

        rest(&mut world, canvas);
        ask(&world, canvas, [63.0, 50.0]);
        ask(&world, canvas, [64.0, 50.0]);
        assert_eq!(planned(), 1, "the frame that took {flag:?} left another canvas");
    }
}

#[test]
fn an_opacity_the_compositor_carries_keeps_no_plan() {
    let (mut world, canvas) = world_of(PAGE);
    let panel = node_index(&world, canvas, "#panel");
    ask(&world, canvas, ON_PANEL);
    assert_eq!(planned(), 1);

    world
        .get_component_mut::<UIComputedStyle>(panel)
        .expect("styled")
        .compositor_opacity = Some(0.5);

    ask(&world, canvas, [61.0, 50.0]);
    ask(&world, canvas, [62.0, 50.0]);
    assert_eq!(planned(), 2, "it decides what stacks and moves without a mark");
}

#[test]
fn a_box_raised_over_another_is_what_the_next_point_lands_on() {
    let (mut world, canvas) = world_of(STACK);
    let under = node_index(&world, canvas, "#under");
    let over = node_index(&world, canvas, "#over");
    assert_eq!(ask(&world, canvas, [20.0, 20.0]), Some(UICanvasTarget::Element(over)));

    let raised = document_from_world(&mut world, canvas)
        .get_element_by_id("under")
        .expect("mounted")
        .style()
        .set_property("z-index", "3");
    assert_eq!(raised, Ok(true));
    rest(&mut world, canvas);

    assert_eq!(
        ask(&world, canvas, [30.0, 20.0]),
        Some(UICanvasTarget::Element(under)),
        "at a point not asked before"
    );
    assert_eq!(ask(&world, canvas, [20.0, 20.0]), Some(UICanvasTarget::Element(under)));
}

#[test]
fn rows_put_in_taken_out_and_moved_are_what_the_points_land_on() {
    let (mut world, canvas) = input_canvas(&markup("false"), 300, 300);
    with_canvas_mut(&mut world, canvas, |world, state| fill(world, state, 3));
    rest(&mut world, canvas);
    // Rows are 20 tall from the top of the list, and their buttons end at 40.
    let row_at = |world: &World, at: [f32; 2]| {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).expect("mounted");
        let list = state.element_handle(world, "list").expect("the list");
        let Some(UICanvasTarget::Element(hit)) = canvas_target_at(world, state, canvas, at, &UIModalReach::default())
        else {
            panic!("no row at {at:?}");
        };
        (0..4).find(|&record| {
            state
                .collection_item_handle(world, list, &key(record), "row")
                .and_then(|row| state.resolve(world, row).ok())
                == Some(hit)
        })
    };
    let change = |world: &mut World, change: UICollectionChange| {
        with_canvas_mut(world, canvas, |world, state| {
            apply_presentation_collection_diff(world, state, collection(), &[change]).expect("the change is taken");
        });
        rest(world, canvas);
    };
    assert_eq!(row_at(&world, [150.0, 10.0]), Some(0));

    change(
        &mut world,
        UICollectionChange::Insert {
            after: None,
            record: UICollectionRecord::new(key(3), vec![]),
        },
    );
    assert_eq!(row_at(&world, [151.0, 10.0]), Some(3), "a row put in first");
    assert_eq!(row_at(&world, [151.0, 30.0]), Some(0));

    change(&mut world, UICollectionChange::Remove { key: key(3) });
    assert_eq!(row_at(&world, [152.0, 10.0]), Some(0), "the row taken out again");

    change(
        &mut world,
        UICollectionChange::Move {
            key: key(0),
            after: Some(key(1)),
        },
    );
    assert_eq!(
        row_at(&world, [153.0, 10.0]),
        Some(1),
        "the first row moved under the second"
    );
    assert_eq!(row_at(&world, [153.0, 30.0]), Some(0));
}

#[test]
fn a_pointer_that_travels_along_a_bar_looks_for_the_scrolling_boxes_once() {
    let (world, canvas) = world_of(PAGE);
    let scroller = node_index(&world, canvas, "#scroller");

    for step in 0..5 {
        let landed = ask(&world, canvas, [188.0, 46.0 + step as f32]);
        assert!(
            matches!(&landed, Some(UICanvasTarget::Scrollbar(bar)) if bar.node == scroller),
            "{landed:?}"
        );
    }
    assert_eq!((reads(), walked()), (5, 1), "every point asks the boxes found once");
}

#[test]
fn a_mark_of_any_kind_has_the_scrolling_boxes_looked_for_again() {
    for flag in [
        DirtyFlags::STYLE_DIRTY,
        DirtyFlags::LAYOUT_DIRTY,
        DirtyFlags::PAINT_DIRTY,
        DirtyFlags::SEMANTICS_DIRTY,
    ] {
        let (mut world, canvas) = world_of(PAGE);
        let panel = node_index(&world, canvas, "#panel");
        ask(&world, canvas, ON_BAR);
        assert_eq!(walked(), 1);

        with_canvas_mut(&mut world, canvas, |world, state| {
            state.mark_local(world, panel, flag);
        });
        ask(&world, canvas, [188.0, 51.0]);
        ask(&world, canvas, [188.0, 52.0]);
        assert_eq!(walked(), 2, "what {flag:?} stands for may show at any ask");

        rest(&mut world, canvas);
        ask(&world, canvas, [188.0, 53.0]);
        ask(&world, canvas, [188.0, 54.0]);
        assert_eq!(walked(), 1, "the frame that took {flag:?} left another canvas");
    }
}

#[test]
fn a_bar_follows_the_box_it_scrolls_at_the_next_point() {
    let (mut world, canvas) = world_of(PAGE);
    let scroller = node_index(&world, canvas, "#scroller");
    let Some(UICanvasTarget::Scrollbar(before)) = ask(&world, canvas, ON_BAR) else {
        panic!("no bar at {ON_BAR:?}");
    };

    let moved = with_canvas_mut(&mut world, canvas, |world, state| {
        scroll_to(world, state, scroller, [0.0, 40.0])
    });
    assert_eq!(moved, Some([0.0, 40.0]));
    let Some(UICanvasTarget::Scrollbar(unsettled)) = ask(&world, canvas, [188.0, 51.0]) else {
        panic!("no bar before any pass has run");
    };
    assert!(unsettled.bar.thumb[1] > before.bar.thumb[1], "{unsettled:?}");

    rest(&mut world, canvas);
    let Some(UICanvasTarget::Scrollbar(after)) = ask(&world, canvas, [188.0, 52.0]) else {
        panic!("no bar after the frame settled");
    };
    assert_eq!(after.bar.thumb, unsettled.bar.thumb);
}

#[test]
fn a_box_taken_off_the_canvas_has_no_bar_at_the_next_point() {
    let (mut world, canvas) = world_of(PAGE);
    assert!(matches!(
        ask(&world, canvas, ON_BAR),
        Some(UICanvasTarget::Scrollbar(_))
    ));

    let hidden = document_from_world(&mut world, canvas)
        .get_element_by_id("scroller")
        .expect("mounted")
        .style()
        .set_property("display", "none");
    assert_eq!(hidden, Ok(true));
    rest(&mut world, canvas);

    let landed = ask(&world, canvas, [188.0, 51.0]);
    assert!(!matches!(landed, Some(UICanvasTarget::Scrollbar(_))), "{landed:?}");
}

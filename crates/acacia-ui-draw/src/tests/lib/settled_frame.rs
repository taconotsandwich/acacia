//! What a paint draws from beyond the paint flags its elements carry, pinned
//! across paints: each test runs frames until one leaves nothing to do,
//! changes one such input, and reads the paint that follows.

use super::canvas_mount::{CHILD_DOC, FILL, overlay, paint_world};
use super::*;
use acacia_core::{Color, Entity};
use acacia_ui_mount::UIComputedStyle;
use acacia_ui_mount::canvas::UICanvas;
use acacia_ui_mount::canvas_state::UIDebugHighlight;

/// One box, filled in red.
const BOX_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#box { position: absolute; left: 40px; top: 20px; width: 100px; height: 60px; background-color: #ff0000; }
</style></head><body><div id="box"></div></body></html>"#;

/// Every pass a paint follows, then the paint.
fn frame(world: &mut World) {
    ui_frame_context_system(world);
    ui_style_resolution_system(world);
    ui_layout_system(world);
    ui_text_shaping_system(world);
    ui_semantics_system(world);
    ui_paint_system(world);
}

/// [`frame`] for a world whose canvases are `UICanvas` components.
fn synced_frame(world: &mut World) {
    ui_canvas_sync_system(world);
    frame(world);
}

/// Run `frame` until the next one has nothing left to do.
fn settle_with(world: &mut World, frame: fn(&mut World)) {
    for _ in 0..3 {
        frame(world);
    }
}

/// The alpha the one red fill is drawn with.
fn fill_alpha(world: &World) -> f32 {
    let list = world.resource::<UIDrawList>();
    let fills: Vec<f32> = list
        .rect_instances
        .iter()
        .filter(|rect| rect.color[..3] == FILL[..3] && rect.border_widths == [0.0; 4])
        .map(|rect| rect.color[3])
        .collect();
    assert_eq!(fills.len(), 1, "one red fill is drawn: {fills:?}");
    fills[0]
}

/// Have the compositor carry `opacity` for `node`, the way a moving
/// transition does: on the computed style, with no flag on the element.
fn carry(world: &mut World, node: Entity, opacity: Option<f32>) {
    world
        .get_component_mut::<UIComputedStyle>(node)
        .expect("the element is styled")
        .compositor_opacity = opacity;
}

/// The overlay entry `canvas` draws.
fn entry(world: &World, canvas: Entity) -> UICanvasDrawEntry {
    world
        .resource::<UIOverlayDrawList>()
        .entries
        .iter()
        .find(|entry| entry.entity == canvas)
        .expect("the canvas draws an entry")
        .clone()
}

#[test]
fn an_opacity_the_compositor_carries_reaches_the_paint_after_each_write() {
    let (mut world, canvas) = input_canvas(BOX_DOC, 200, 300);
    settle_with(&mut world, frame);
    assert_eq!(fill_alpha(&world), 1.0);
    let node = node_index(&world, canvas, "#box");

    carry(&mut world, node, Some(0.5));
    frame(&mut world);
    assert_eq!(fill_alpha(&world), 0.5);

    carry(&mut world, node, Some(0.25));
    frame(&mut world);
    assert_eq!(fill_alpha(&world), 0.25);

    frame(&mut world);
    assert_eq!(fill_alpha(&world), 0.25, "a frame that writes nothing keeps it");

    carry(&mut world, node, None);
    frame(&mut world);
    assert_eq!(fill_alpha(&world), 1.0);
}

#[test]
fn a_canvas_setting_that_marks_no_element_reaches_the_next_entry() {
    let mut world = paint_world();
    let canvas = world.spawn();
    world.add_component(canvas, overlay(CHILD_DOC));
    settle_with(&mut world, synced_frame);
    let set = |entry: &UICanvasDrawEntry| (entry.sort_layer, entry.sort_order, entry.depth_test, entry.face_camera);
    let before = entry(&world, canvas);
    assert_eq!(set(&before), (1, 0, false, false));

    {
        let settings = world
            .get_component_mut::<UICanvas>(canvas)
            .expect("the canvas is a component");
        settings.set_sort_layer(3);
        settings.set_sort_order(7);
        settings.set_depth_test(true);
        settings.set_face_camera(true);
    }
    synced_frame(&mut world);

    let after = entry(&world, canvas);
    assert_eq!(set(&after), (3, 7, true, true));
    assert_eq!(
        (after.batch_start, after.batch_count),
        (before.batch_start, before.batch_count),
        "the canvas draws what it drew"
    );
}

#[test]
fn the_debug_highlight_set_moved_and_cleared_reaches_the_next_paint() {
    let (mut world, _) = input_canvas(BOX_DOC, 200, 300);
    settle_with(&mut world, frame);
    let rects = |world: &World| -> Vec<[[f32; 4]; 4]> {
        world
            .resource::<UIDrawList>()
            .rect_instances
            .iter()
            .map(|rect| {
                [
                    [rect.position[0], rect.position[1], rect.size[0], rect.size[1]],
                    rect.color,
                    rect.corner_radii,
                    rect.border_widths,
                ]
            })
            .collect()
    };
    let plain = rects(&world);

    world.insert_resource(UIDebugHighlight {
        rect: Some([10.0, 10.0, 50.0, 40.0]),
        color: Color::WHITE,
        thickness: 2.0,
    });
    frame(&mut world);
    let outlined = rects(&world);
    assert!(outlined.len() > plain.len(), "the outline adds rects");

    world.resource_mut::<UIDebugHighlight>().rect = Some([30.0, 10.0, 50.0, 40.0]);
    frame(&mut world);
    let moved = rects(&world);
    assert_eq!(moved.len(), outlined.len());
    assert_ne!(moved, outlined, "the outline is drawn where it now is");

    world.resource_mut::<UIDebugHighlight>().rect = None;
    frame(&mut world);
    assert_eq!(rects(&world), plain, "nothing is left of the outline");
}

#[test]
fn a_canvas_that_is_gone_leaves_the_next_paint() {
    let mut world = paint_world();
    let kept = world.spawn();
    world.add_component(kept, overlay(CHILD_DOC));
    let gone = world.spawn();
    world.add_component(gone, overlay(CHILD_DOC));
    settle_with(&mut world, synced_frame);
    assert_eq!(world.resource::<UIOverlayDrawList>().entries.len(), 2);
    let both = world.resource::<UIDrawList>().batches.len();

    world.despawn(gone);
    synced_frame(&mut world);

    let entries = &world.resource::<UIOverlayDrawList>().entries;
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].entity, kept);
    assert!(world.resource::<UIDrawList>().batches.len() < both);
}

#[test]
fn draw_lists_put_in_place_of_the_painted_ones_are_filled_by_the_next_paint() {
    let (mut world, canvas) = input_canvas(BOX_DOC, 200, 300);
    settle_with(&mut world, frame);
    let batches = world.resource::<UIDrawList>().batches.len();
    assert!(batches > 0);

    world.insert_resource(UIDrawList::new());
    world.insert_resource(UIOverlayDrawList::new());
    frame(&mut world);

    assert_eq!(world.resource::<UIDrawList>().batches.len(), batches);
    assert_eq!(entry(&world, canvas).batch_count, batches);
    assert_eq!(fill_alpha(&world), 1.0);
}

#[test]
fn a_derived_box_follows_its_owner_through_a_resize() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#panel { margin-left: 50%; width: 40px; height: 40px; }
</style></head><body><div id="panel"></div></body></html>"#;
    let (mut world, canvas) = input_canvas(doc, 300, 300);
    let panel = node_index(&world, canvas, "#panel");
    with_canvas_mut(&mut world, canvas, |world, state| {
        assert!(state.reconcile_generated_box(
            world,
            panel,
            acacia_ui_style::PseudoElement::Before,
            Some(super::derived_box_style([0.0, 1.0, 0.0], 10.0)),
        ));
    });
    settle_with(&mut world, frame);
    let left = |world: &World| {
        let rects = &world.resource::<UIDrawList>().rect_instances;
        rects[super::rect_position(rects, [0.0, 1.0, 0.0])].position[0]
    };
    assert_eq!(left(&world), 150.0);

    world.resource_mut::<WindowState>().width = 200;
    frame(&mut world);
    assert_eq!(left(&world), 100.0);
}

#[test]
fn a_derived_text_shaped_a_frame_after_its_mark_is_drawn_by_that_frame() {
    let (mut world, canvas) = input_canvas(BOX_DOC, 200, 300);
    let owner = node_index(&world, canvas, "#box");
    let derive = |world: &mut World, text: &str| {
        with_canvas_mut(world, canvas, |world, state| {
            let style = acacia_ui_style::ComputedStyle {
                content: acacia_ui_style::GeneratedContent::Text(String::from(text)),
                ..super::derived_box_style([0.0, 1.0, 0.0], 80.0)
            };
            assert!(state.reconcile_generated_box(world, owner, acacia_ui_style::PseudoElement::Before, Some(style)));
            state.mark_dirty_slot(world, owner, DirtyFlags::LAYOUT_DIRTY);
        });
    };
    let glyphs = |world: &World| world.resource::<UIDrawList>().text_instances.len();
    derive(&mut world, "x");
    settle_with(&mut world, frame);
    assert_eq!(glyphs(&world), 1);

    // The text is written once the frame's layout has run, so the frame ends
    // without shaping it and the next one both shapes and draws it.
    derive(&mut world, "xyz");
    ui_semantics_system(&mut world);
    ui_paint_system(&mut world);
    frame(&mut world);

    assert_eq!(glyphs(&world), 3);
}

//! What a paint draws from beyond the paint flags its elements carry, pinned
//! across paints: each test runs frames until one leaves nothing to do,
//! changes one such input, and reads the paint that follows. A frame that
//! changes none of them keeps the batches the last paint built.

use super::canvas_mount::{CHILD_DOC, FILL, HOST_DOC, mount_child, overlay, paint_world};
use super::*;
use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_core::{AssetId, Color, Entity};
use acacia_ui_mount::UIComputedStyle;
use acacia_ui_mount::canvas::UICanvas;
use acacia_ui_mount::canvas_state::UIDebugHighlight;
use acacia_ui_mount::components::UILayoutState;
use acacia_ui_mount::{UIImage, set_element_image, ui_element_image_system};

/// One box, filled in red.
const BOX_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#box { position: absolute; left: 40px; top: 20px; width: 100px; height: 60px; background-color: #ff0000; }
</style></head><body><div id="box"></div></body></html>"#;

/// Every pass a paint follows, then the paint.
fn frame(world: &mut World) {
    update(world);
    paint(world);
}

/// Every pass a paint follows.
fn update(world: &mut World) {
    ui_frame_context_system(world);
    ui_style_resolution_system(world);
    ui_layout_system(world);
    ui_text_shaping_system(world);
    ui_semantics_system(world);
}

/// The paint. The primary window is named as changed before it exactly when
/// it draws otherwise than the last one.
fn paint(world: &mut World) {
    let named = !changed_windows(world).is_empty();
    let before = drawn(world);
    ui_paint_system(world);
    assert_eq!(named, drawn(world) != before);
}

/// What a paint leaves behind: where its batches are, how many, and the entry
/// of each canvas.
fn drawn(world: &World) -> (usize, usize, Vec<UICanvasDrawEntry>) {
    let entries = world.resource::<UIOverlayDrawList>().entries.clone();
    (batches_at(world), world.resource::<UIDrawList>().batches.len(), entries)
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
        .set_compositor_opacity(opacity);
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
    assert_eq!(set(&before), (SortLayer::new(1), SortOrder::new(0), false, false));

    {
        let mut settings = world
            .get_component_mut::<UICanvas>(canvas)
            .expect("the canvas is a component");
        settings.set_sort_layer(SortLayer::new(3));
        settings.set_sort_order(SortOrder::new(7));
        settings.set_depth_test(true);
        settings.set_face_camera(true);
    }
    synced_frame(&mut world);

    let after = entry(&world, canvas);
    assert_eq!(set(&after), (SortLayer::new(3), SortOrder::new(7), true, true));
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
    paint(&mut world);
    frame(&mut world);

    assert_eq!(glyphs(&world), 3);
}

/// Where the frame's batches are held. A paint builds its batches while the
/// last ones are still held, so it never leaves them at the address they had.
fn batches_at(world: &World) -> usize {
    world.resource::<UIDrawList>().batches.as_ptr().addr()
}

#[test]
fn a_frame_that_changes_nothing_keeps_the_batches_the_last_paint_built() {
    let (mut world, canvas) = input_canvas(BOX_DOC, 200, 300);
    settle_with(&mut world, frame);
    let built = batches_at(&world);
    let span = |world: &World| {
        let entry = entry(world, canvas);
        (entry.view_index, entry.view_count, entry.batch_start, entry.batch_count)
    };
    let drawn = span(&world);

    frame(&mut world);

    assert_eq!(batches_at(&world), built);
    assert_eq!(span(&world), drawn, "the entry still names what the canvas drew");
    assert_eq!(fill_alpha(&world), 1.0);
}

/// The rows marked changed after `since`, as the component's name and its
/// entity.
fn changed_after(world: &World, since: acacia_ecs::ChangeCursor) -> Vec<(&'static str, Entity)> {
    let read = world.change_read(&acacia_ecs::ChangeReader::from_cursor(since));
    world
        .component_registry()
        .iter()
        .flat_map(|component| {
            world
                .iter_component_changes_by_id(component.type_id, read)
                .map(|change| (component.name, change.entity))
        })
        .collect()
}

/// A box, a line of text and a text field with a value.
const MIXED_DOC: &str = r#"<!DOCTYPE html><html><body>
<div id="box" style="width: 40px; height: 20px; background-color: #ff0000"></div>
<p id="text">Some text</p>
<input id="field" value="a value">
</body></html>"#;

#[test]
fn a_frame_that_changes_nothing_marks_no_component_changed() {
    let (mut world, _canvas) = input_canvas(MIXED_DOC, 200, 300);
    settle_with(&mut world, frame);

    let settled = world.change_cursor();
    frame(&mut world);

    assert_eq!(changed_after(&world, settled), []);
}

#[test]
fn a_paint_marks_only_the_elements_whose_flag_it_clears() {
    let (mut world, canvas) = input_canvas(MIXED_DOC, 200, 300);
    settle_with(&mut world, frame);
    let node = node_index(&world, canvas, "#box");
    world
        .get_component_mut::<UILayoutState>(node)
        .expect("the element is laid out")
        .mark_exactly(DirtyFlags::PAINT_DIRTY);

    let flagged = world.change_cursor();
    ui_paint_system(&mut world);

    assert_eq!(changed_after(&world, flagged), [("UILayoutState", node)]);
}

#[test]
fn a_mark_on_an_element_is_painted_whichever_way_it_was_made() {
    let (mut world, canvas) = input_canvas(BOX_DOC, 200, 300);
    let node = node_index(&world, canvas, "#box");
    let flag = |world: &mut World, flags: DirtyFlags| {
        world
            .get_component_mut::<UILayoutState>(node)
            .expect("the element is laid out")
            .mark_exactly(flags);
    };

    // A flag written past the element's own mark, as a scrollbar's hover is.
    settle_with(&mut world, frame);
    let built = batches_at(&world);
    flag(&mut world, DirtyFlags::PAINT_DIRTY);
    frame(&mut world);
    assert_ne!(batches_at(&world), built);

    // A mark the frame's semantic pass has read: the canvas's revision moved.
    settle_with(&mut world, frame);
    let built = batches_at(&world);
    flag(&mut world, DirtyFlags::SEMANTICS_DIRTY);
    frame(&mut world);
    assert_ne!(batches_at(&world), built);

    // A mark made after that pass, which the paint finds on the element.
    settle_with(&mut world, frame);
    let built = batches_at(&world);
    flag(&mut world, DirtyFlags::SEMANTICS_DIRTY);
    paint(&mut world);
    assert_ne!(batches_at(&world), built);
}

#[test]
fn a_frame_that_changes_nothing_leaves_a_mounted_canvas_where_it_was_drawn() {
    let mut world = paint_world();
    let host = world.spawn();
    world.add_component(host, overlay(HOST_DOC));
    synced_frame(&mut world);
    let child = mount_child(&mut world, host);
    settle_with(&mut world, synced_frame);
    let layers = |world: &World| {
        world
            .resource::<UIDocumentStore>()
            .get(child)
            .and_then(|state| state.mount)
            .and_then(|mount| mount.layers)
    };
    let built = batches_at(&world);
    let drawn_in = layers(&world);
    assert!(drawn_in.is_some(), "the host drew the mounted canvas");

    synced_frame(&mut world);

    assert_eq!(batches_at(&world), built);
    assert_eq!(layers(&world), drawn_in);
}

/// [`paint_world`] with a second window beside the primary one.
fn two_window_world() -> World {
    let mut world = paint_world();
    let mut windows = acacia_window::Windows::from_primary(world.resource::<WindowState>().clone());
    windows.insert(WindowState {
        id: SECOND_WINDOW,
        ..world.resource::<WindowState>().clone()
    });
    world.insert_resource(windows);
    world
}

/// A canvas of [`BOX_DOC`] on each window of [`two_window_world`], the primary
/// window's first.
fn canvas_on_each_window() -> (World, [Entity; 2]) {
    let mut world = two_window_world();
    let canvases = [PRIMARY_WINDOW_ID, SECOND_WINDOW].map(|window| {
        let canvas = world.spawn();
        world.add_component(canvas, overlay(BOX_DOC).with_target_window(window));
        canvas
    });
    settle_with(&mut world, synced_frame);
    (world, canvases)
}

/// The windows the passes before a paint leave changed, and the paint.
fn windows_of_the_next_frame(world: &mut World) -> Vec<acacia_window::WindowId> {
    ui_canvas_sync_system(world);
    update(world);
    let changed = changed_windows(world).into_iter().collect();
    ui_paint_system(world);
    assert!(changed_windows(world).is_empty(), "the paint drew them all");
    changed
}

#[test]
fn a_change_on_one_window_names_that_window_alone() {
    let (mut world, canvases) = canvas_on_each_window();
    assert_eq!(windows_of_the_next_frame(&mut world), []);

    for (canvas, window) in canvases.into_iter().zip([PRIMARY_WINDOW_ID, SECOND_WINDOW]) {
        let node = node_index(&world, canvas, "#box");
        carry(&mut world, node, Some(0.5));
        assert_eq!(windows_of_the_next_frame(&mut world), [window]);
    }
}

#[test]
fn a_canvas_that_changes_windows_names_the_one_it_left_and_the_one_it_is_on() {
    let (mut world, [_, moved]) = canvas_on_each_window();

    world
        .get_component_mut::<UICanvas>(moved)
        .expect("the canvas is a component")
        .set_target_window(PRIMARY_WINDOW_ID);
    assert_eq!(
        windows_of_the_next_frame(&mut world),
        [PRIMARY_WINDOW_ID, SECOND_WINDOW]
    );

    world.despawn(moved);
    assert_eq!(windows_of_the_next_frame(&mut world), [PRIMARY_WINDOW_ID]);
}

#[test]
fn a_canvas_drawn_inside_another_names_the_window_of_its_host() {
    let mut world = two_window_world();
    let host = world.spawn();
    world.add_component(host, overlay(HOST_DOC).with_target_window(SECOND_WINDOW));
    synced_frame(&mut world);
    let child = mount_child(&mut world, host);
    settle_with(&mut world, synced_frame);

    let root = world.resource::<UIDocumentStore>().get(child).unwrap().root();
    world
        .get_component_mut::<UILayoutState>(root)
        .expect("the element is laid out")
        .mark_exactly(DirtyFlags::PAINT_DIRTY);

    assert_eq!(windows_of_the_next_frame(&mut world), [SECOND_WINDOW]);
}

/// Hand the box of `canvas` the image `parts` name, as a script does.
fn hand(world: &mut World, canvas: Entity, parts: TextureRefParts) {
    let node = node_index(world, canvas, "#box");
    let image = UIImage::from(texture_ref_from_parts(parts));
    set_element_image(world, canvas, node, image).expect("nothing else attached an image");
}

/// The windows named right after a frame drew every change.
fn windows_named_after_a_frame(world: &mut World) -> Vec<acacia_window::WindowId> {
    update(world);
    ui_paint_system(world);
    changed_windows(world).into_iter().collect()
}

#[test]
fn a_texture_an_element_copies_names_its_window_until_it_is_taken_back() {
    let (mut world, [_, second]) = canvas_on_each_window();
    for parts in [
        TextureRefParts::RuntimeTexture(7),
        TextureRefParts::RuntimeRenderTexture(7),
        TextureRefParts::RenderTexture(AssetId::new()),
    ] {
        hand(&mut world, second, parts);
        for _ in 0..2 {
            assert_eq!(windows_named_after_a_frame(&mut world), [SECOND_WINDOW]);
        }
    }

    hand(&mut world, second, TextureRefParts::Nil);
    assert_eq!(windows_of_the_next_frame(&mut world), [SECOND_WINDOW]);
    assert_eq!(windows_of_the_next_frame(&mut world), []);
}

#[test]
fn a_texture_that_is_gone_names_its_window_once_more() {
    let (mut world, [_, second]) = canvas_on_each_window();
    hand(&mut world, second, TextureRefParts::RuntimeTexture(7));
    assert_eq!(windows_named_after_a_frame(&mut world), [SECOND_WINDOW]);

    // No registry holds the texture, so the element shows its content again.
    ui_element_image_system(&mut world);
    assert_eq!(windows_of_the_next_frame(&mut world), [SECOND_WINDOW]);
    assert_eq!(windows_of_the_next_frame(&mut world), []);
}

#[test]
fn a_texture_asset_names_its_window_when_it_is_set_and_when_it_is_taken_back() {
    let (mut world, [_, second]) = canvas_on_each_window();
    for parts in [TextureRefParts::Texture(AssetId::new()), TextureRefParts::Nil] {
        hand(&mut world, second, parts);
        assert_eq!(windows_of_the_next_frame(&mut world), [SECOND_WINDOW]);
        assert_eq!(windows_of_the_next_frame(&mut world), []);
    }
}

#[test]
fn a_world_with_no_canvas_names_no_window() {
    assert!(changed_windows(&World::new()).is_empty());
    assert!(changed_windows(&paint_world()).is_empty());
}

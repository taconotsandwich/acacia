#[test]
fn scrolling_moves_cached_paint_and_hit_targets_under_stationary_clip() {
    let document = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#viewport {
  position: absolute;
  left: 10px;
  top: 10px;
  width: 100px;
  height: 50px;
  overflow: scroll;
  background-color: blue;
}
#target {
  position: absolute;
  left: 0;
  top: 40px;
  width: 100px;
  height: 40px;
  background-color: red;
}
</style></head><body><div id="viewport"><div id="target"></div></div></body></html>"#;
    let (mut world, entity) = input_canvas(document, 200, 200);
    let viewport = node_index(&world, entity, "#viewport");
    let target = node_index(&world, entity, "#target");

    // Populate the absolute-coordinate geometry cache before scrolling.
    ui_paint_system(&mut world);

    drive_window_wheel(&mut world, [20.0, 20.0], &[], [0.0, -20.0]);
    ui_input_system(&mut world);

    {
        let state = canvas(&world, entity);
        assert_eq!(state.nodes[viewport as usize].scroll_offset, [0.0, 20.0]);
        assert!(
            state.nodes[target as usize]
                .dirty
                .contains(DirtyFlags::PAINT_DIRTY),
            "scrolling must invalidate cached descendant geometry"
        );
        assert_eq!(hit_test_canvas_at(&state, [20.0, 35.0]), Some(target));
        assert_ne!(
            hit_test_canvas_at(&state, [20.0, 70.0]),
            Some(target),
            "the moved child must not hit outside the stationary scroll clip"
        );
    }

    ui_paint_system(&mut world);
    let draw_list = world.resource::<UiDrawList>();
    let target_rect = draw_list
        .rect_instances
        .iter()
        .find(|rect| rect.color[0] > 0.9 && rect.color[1] < 0.1 && rect.color[2] < 0.1)
        .expect("red target geometry");
    assert_eq!(target_rect.position, [10.0, 30.0]);
    assert!(
        draw_list
            .batches
            .iter()
            .any(|batch| draw_list.scissor(batch) == Some([10, 10, 100, 50])),
        "overflow: scroll must paint through the viewport's stationary clip"
    );
}

#[test]
fn nested_scroll_offsets_accumulate_independently_on_both_axes() {
    let document = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#outer { position: absolute; left: 10px; top: 20px; width: 160px; height: 140px; }
#inner { position: absolute; left: 30px; top: 40px; width: 100px; height: 80px; }
#target { position: absolute; left: 13px; top: 17px; width: 10px; height: 10px; }
</style></head><body><div id="outer"><div id="inner"><div id="target"></div></div></div></body></html>"#;
    let (mut world, entity) = input_canvas(document, 240, 220);
    let outer = node_index(&world, entity, "#outer");
    let inner = node_index(&world, entity, "#inner");
    let target = node_index(&world, entity, "#target");

    let rect = {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(entity).expect("canvas");
        state.nodes[outer as usize].scroll_offset = [3.0, 5.0];
        state.nodes[inner as usize].scroll_offset = [7.0, 11.0];
        super::controls::absolute_layout_rect(state, target).expect("target layout")
    };

    assert_eq!([rect.x, rect.y], [43.0, 61.0]);
}

// -----------------------------------------------------------------------
// Canonical viewport, extent and routing.
//
// A box that scrolls holds a viewport, a content extent and an offset within
// the two, and one seam derives all three. These cover what the extent is
// measured from, how far an offset may go, which box a movement reaches, and
// what `overscroll-behavior` does to a movement the box has no room for.
// -----------------------------------------------------------------------

/// A 100x50 scroll container holding whatever `content` says, on a 200x200
/// canvas, so a wheel at `[20, 20]` lands inside it.
fn scroll_canvas(viewport_css: &str, content: &str) -> (World, acacia_core::Entity) {
    let doc = format!(
        r#"<html><head><style>
html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }}
#viewport {{ position: absolute; left: 0; top: 0; width: 100px; height: 50px;
             overflow: scroll; {viewport_css} }}
div {{ position: absolute; left: 0; }}
</style></head><body><div id="viewport">{content}</div></body></html>"#
    );
    input_canvas(&doc, 200, 200)
}

#[test]
fn pointer_motion_without_layout_reuses_scroll_extents() {
    let content: String = (0..32)
        .map(|row| {
            format!(
                "<div style='top:{}px;width:100px;height:10px'></div>",
                row * 10
            )
        })
        .collect();
    let (mut world, entity) = scroll_canvas("", &content);
    pointer_frame(&mut world, [20.0, 20.0], &[]);
    ui_paint_system(&mut world);
    super::scroll::take_extent_visits();

    for x in 21..25 {
        pointer_frame(&mut world, [x as f32, 20.0], &[]);
        ui_paint_system(&mut world);
    }
    assert_eq!(
        super::scroll::take_extent_visits(),
        0,
        "four pointer/paint frames with unchanged layout must visit no extent descendants"
    );

    wheel_at(&mut world, [20.0, 20.0], [0.0, -20.0]);
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 20.0]);
    assert_eq!(
        super::scroll::take_extent_visits(),
        0,
        "scrolling changes the offset without changing the unscrolled extent"
    );
}

fn viewport_scroll_area(world: &World, entity: acacia_core::Entity) -> super::scroll::ScrollArea {
    let viewport = node_index(world, entity, "#viewport");
    let state = canvas(world, entity);
    super::scroll::area(state.scroll_view(), viewport).unwrap()
}

#[test]
fn relayout_refreshes_the_scroll_extent() {
    let (mut world, entity) = scroll_canvas(
        "",
        "<div id='target' style='width:100px;height:80px'></div>",
    );
    assert_eq!(viewport_scroll_area(&world, entity).limit(), [0.0, 30.0]);
    {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        let target = state.element_handle("target").unwrap();
        crate::presentation::set_presentation_style(
            state,
            target,
            acacia_ui_style::longhand_id("height").unwrap(),
            &crate::tests::px_value(180.0),
            &[],
        )
        .unwrap();
    }
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    assert_eq!(viewport_scroll_area(&world, entity).limit(), [0.0, 130.0]);
}

#[test]
fn changing_descendant_clipping_refreshes_the_scroll_extent() {
    let document = r#"<html><head><style>
html, body { margin:0; padding:0; width:100%; height:100%; }
#viewport { width:100px; height:50px; overflow:scroll; }
#clip { width:100px; height:20px; overflow:clip; }
#clip.open { overflow:visible; }
#leaf { width:100px; height:200px; }
</style></head><body><div id="viewport"><div id="clip"><div id="leaf"></div></div></div></body></html>"#;
    let (mut world, entity) = input_canvas(document, 200, 200);
    assert_eq!(viewport_scroll_area(&world, entity).limit(), [0.0, 0.0]);
    {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        let clip = state.element_handle("clip").unwrap();
        crate::presentation::set_presentation_class(state, clip, "open", true).unwrap();
    }
    ui_style_resolution_system(&mut world);
    assert_eq!(
        viewport_scroll_area(&world, entity).limit(),
        [0.0, 150.0],
        "clipping changes are visible even before the following layout pass"
    );
}

/// The boxes this frame published a scroll for, with the pixels each took.
fn frame_scrolls(world: &World) -> Vec<(u32, [f32; 2])> {
    world
        .resource::<UiActionStream>()
        .current_frame_actions()
        .iter()
        .filter(|record| record.event.what() == (UiEventId::Scroll, UiEventPhase::Update))
        .map(|record| match record.event.payload.data() {
            Ok(UiActionPayloadData::Scroll(scroll)) => {
                (record.node, [scroll.delta_x, scroll.delta_y])
            }
            other => panic!("a scroll action must carry a scroll, got {other:?}"),
        })
        .collect()
}

/// Turn the wheel by `delta` over `position` and route the frame on its own.
fn wheel_at(world: &mut World, position: [f32; 2], delta: [f32; 2]) {
    drive_window_wheel(world, position, &[], delta);
    route_frame(world);
}

/// The offset `selector` holds.
fn offset_of(world: &World, entity: acacia_core::Entity, selector: &str) -> [f32; 2] {
    let node = node_index(world, entity, selector);
    canvas(world, entity).nodes[node as usize].scroll_offset
}

/// Turn the wheel by `delta`, counted in `unit`, over `position` in physical
/// window pixels, as a report that moves a box at once, and route the frame on
/// its own.
fn wheel_in(
    world: &mut World,
    position: [f32; 2],
    unit: acacia_window::WindowWheelUnit,
    delta: [f32; 2],
) {
    let frames = world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, position, &[]);
    frames.drive_wheel(
        PRIMARY_WINDOW_ID,
        acacia_window::WindowWheel {
            unit,
            phase: acacia_window::WindowWheelPhase::Cancelled,
            delta,
        },
    );
    route_frame(world);
}

#[test]
fn a_wheel_line_and_a_trackpad_pixel_each_carry_slints_distance_the_platforms_way() {
    use acacia_window::WindowWheelUnit::{Lines, Pixels};
    let tall = r#"<div id="content" style="top: 0; width: 100px; height: 250px;"></div>"#;
    let (mut world, entity) = scroll_canvas("", tall);
    let viewport = node_index(&world, entity, "#viewport");

    // The platform's sign is the way the content moves: a notch turned
    // towards the user moves it up, so the box scrolls down a 60-pixel line.
    wheel_in(&mut world, [20.0, 20.0], Lines, [0.0, -1.0]);
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 60.0],
        "one wheel line is Slint's 60 logical pixels"
    );
    assert_eq!(
        frame_scrolls(&world),
        vec![(viewport, [0.0, 60.0])],
        "the action names the box that moved and the pixels it took"
    );
    wheel_in(&mut world, [20.0, 20.0], Lines, [0.0, 1.0]);
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 0.0],
        "a notch the other way brings the content back down"
    );

    // A trackpad reports physical pixels: on a window drawn at twice the
    // density, 90 of them carry the content 45 logical pixels.
    let doc = format!(
        r#"<html><head><style>
html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }}
#viewport {{ position: absolute; left: 0; top: 0; width: 100px; height: 50px;
             overflow: scroll; }}
div {{ position: absolute; left: 0; }}
</style></head><body><div id="viewport">{tall}</div></body></html>"#
    );
    let (mut world, entity) = input_canvas_scaled(&doc, 400, 400, 2.0);
    wheel_in(&mut world, [40.0, 40.0], Pixels, [0.0, -90.0]);
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 45.0],
        "a pixel delta carries the content its logical length"
    );
}

#[test]
fn a_box_scrolls_no_further_than_its_content_reaches_past_it() {
    // 80px of content in a 50px viewport leaves 30px to scroll through.
    let (mut world, entity) = scroll_canvas(
        "",
        r#"<div id="content" style="top: 0; width: 100px; height: 80px;"></div>"#,
    );

    wheel_at(&mut world, [20.0, 20.0], [0.0, -20.0]);
    wheel_at(&mut world, [20.0, 20.0], [0.0, -20.0]);
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 30.0],
        "the offset stops where the content ends"
    );

    wheel_at(&mut world, [20.0, 20.0], [0.0, -20.0]);
    assert_eq!(
        frame_scrolls(&world),
        vec![],
        "a box with no room left publishes no scroll"
    );
}

#[test]
fn content_reaches_as_far_as_the_descendants_that_cut_nothing_off() {
    // The child is 20px tall and holds a box that hangs 80px down out of it.
    let hanging = r#"<div id="child" style="top: 0; width: 100px; height: 20px;">
        <div id="deep" style="top: 60px; width: 100px; height: 20px;"></div>
      </div>"#;
    let (mut world, entity) = scroll_canvas("", hanging);
    wheel_at(&mut world, [20.0, 20.0], [0.0, -40.0]);
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 30.0],
        "content spilling out of a child is still content to scroll to"
    );

    let cut = r#"<div id="child" style="top: 0; width: 100px; height: 20px; overflow: hidden;">
        <div id="deep" style="top: 60px; width: 100px; height: 20px;"></div>
      </div>"#;
    let (mut world, entity) = scroll_canvas("", cut);
    wheel_at(&mut world, [20.0, 20.0], [0.0, -40.0]);
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 0.0],
        "what a child cuts off is the child's own, and reaches no further"
    );
}

/// Two nested scroll containers where only the outer one has room: the inner
/// box holds 20px of content in 50px, the outer 360px in 100px.
fn nested_scroll_canvas(inner_css: &str) -> (World, acacia_core::Entity) {
    let doc = format!(
        r#"<html><head><style>
html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }}
div {{ position: absolute; left: 0; }}
#outer {{ top: 0; width: 100px; height: 100px; overflow-y: scroll; }}
#inner {{ top: 0; width: 100px; height: 50px; overflow-y: scroll; {inner_css} }}
#short {{ top: 0; width: 100px; height: 20px; }}
#tall {{ top: 60px; width: 100px; height: 300px; }}
</style></head><body>
  <div id="outer"><div id="inner"><div id="short"></div></div><div id="tall"></div></div>
</body></html>"#
    );
    input_canvas(&doc, 200, 200)
}

#[test]
fn a_scroll_the_nearest_box_has_no_room_for_carries_on_to_the_box_above() {
    let (mut world, entity) = nested_scroll_canvas("");
    let outer = node_index(&world, entity, "#outer");

    wheel_at(&mut world, [20.0, 10.0], [0.0, -20.0]);

    assert_eq!(
        offset_of(&world, entity, "#inner"),
        [0.0, 0.0],
        "the box the wheel is over has nothing to scroll to"
    );
    assert_eq!(
        offset_of(&world, entity, "#outer"),
        [0.0, 20.0],
        "so the box that holds it takes the movement"
    );
    assert_eq!(frame_scrolls(&world), vec![(outer, [0.0, 20.0])]);
}

#[test]
fn a_box_that_contains_its_overscroll_ends_the_scroll_at_itself() {
    for behavior in ["contain", "none"] {
        let (mut world, entity) =
            nested_scroll_canvas(&format!("overscroll-behavior-y: {behavior};"));

        wheel_at(&mut world, [20.0, 10.0], [0.0, -20.0]);

        assert_eq!(
            offset_of(&world, entity, "#inner"),
            [0.0, 0.0],
            "`overscroll-behavior-y: {behavior}` still leaves the box nothing to scroll to"
        );
        assert_eq!(
            offset_of(&world, entity, "#outer"),
            [0.0, 0.0],
            "`overscroll-behavior-y: {behavior}` keeps the movement off the box above"
        );
        assert_eq!(
            frame_scrolls(&world),
            vec![],
            "`overscroll-behavior-y: {behavior}` leaves nothing scrolled to publish"
        );
    }
}

#[test]
fn an_axis_a_box_contains_leaves_the_other_axis_alone() {
    let (mut world, entity) = nested_scroll_canvas("overscroll-behavior-x: contain;");

    wheel_at(&mut world, [20.0, 10.0], [0.0, -20.0]);

    assert_eq!(
        offset_of(&world, entity, "#outer"),
        [0.0, 20.0],
        "containing the horizontal axis says nothing about the vertical one"
    );
}

#[test]
fn the_box_that_takes_a_wheel_takes_all_of_it_and_reports_what_it_moved() {
    let document = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
div { position: absolute; left: 0; top: 0; }
#outer { width: 100px; height: 100px; overflow-y: scroll; }
#inner { width: 80px; height: 160px; overflow-x: scroll; overflow-y: hidden; }
#wide { width: 300px; height: 50px; }
</style></head><body><div id="outer"><div id="inner"><div id="wide"></div></div></div></body></html>"#;
    let (mut world, entity) = input_canvas(document, 200, 200);
    let outer = node_index(&world, entity, "#outer");
    let inner = node_index(&world, entity, "#inner");

    // `#inner` scrolls across and has room to, so it takes the report the way
    // Slint's Flickable does: whole, though only one axis of it moves it.
    wheel_at(&mut world, [20.0, 20.0], [-20.0, -20.0]);

    assert_eq!(offset_of(&world, entity, "#inner"), [20.0, 0.0]);
    assert_eq!(offset_of(&world, entity, "#outer"), [0.0, 0.0]);
    assert_eq!(
        frame_scrolls(&world),
        vec![(inner, [20.0, 0.0])],
        "the box reports the axis it moved along and no other"
    );

    // A report along the axis it cannot scroll passes it by.
    wheel_at(&mut world, [20.0, 20.0], [0.0, -20.0]);
    assert_eq!(frame_scrolls(&world), vec![(outer, [0.0, 20.0])]);
}

#[test]
fn a_box_governs_only_the_axis_it_actually_scrolls() {
    // `#inner` scrolls across and not down, so what it says about scrolling
    // down is not its to say and the wheel passes it by.
    let document = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
div { position: absolute; left: 0; top: 0; }
#outer { width: 100px; height: 100px; overflow-y: scroll; }
#inner { width: 80px; height: 160px; overflow-x: scroll; overflow-y: hidden;
         overscroll-behavior-y: contain; }
#wide { width: 300px; height: 50px; }
</style></head><body><div id="outer"><div id="inner"><div id="wide"></div></div></div></body></html>"#;
    let (mut world, entity) = input_canvas(document, 200, 200);

    wheel_at(&mut world, [20.0, 20.0], [0.0, -20.0]);

    assert_eq!(
        offset_of(&world, entity, "#outer"),
        [0.0, 20.0],
        "a box that does not scroll the axis does not contain it either"
    );
}

#[test]
fn a_pan_scrolls_the_box_it_travels_over_against_the_travel() {
    let document = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
div { position: absolute; left: 0; top: 0; }
#viewport { width: 100px; height: 100px; overflow: scroll; }
#content { width: 100px; height: 300px; }
</style></head><body><div id="viewport"><div id="content"></div></div></body></html>"#;
    let (mut world, entity) = input_canvas(document, 200, 200);
    let viewport = node_index(&world, entity, "#viewport");

    // The contact lands, travels far enough to be a pan, and then travels
    // again: the frame that recognizes a pan has not moved it yet.
    drive_contacts(&mut world, &[(1, [40.0, 90.0], true)]);
    route_frame(&mut world);
    drive_contacts(&mut world, &[(1, [40.0, 40.0], true)]);
    route_frame(&mut world);
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 0.0]);

    drive_contacts(&mut world, &[(1, [40.0, 20.0], true)]);
    route_frame(&mut world);

    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 20.0],
        "dragging the content up brings what is below it into view"
    );
    assert_eq!(
        frame_scrolls(&world),
        vec![(viewport, [0.0, 20.0])],
        "a pan reports what it scrolled the same way a wheel does"
    );
}

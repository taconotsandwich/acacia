#[test]
fn scrollbar_width_thin_and_none_affect_layout_painting_and_hit_testing() {
    let (mut thin_world, _) = bar_canvas("scrollbar-width: thin;", HALF_ON_SCREEN);
    let (thin_tracks, thin_thumbs) = painted_bars(&thin_world);
    assert_eq!(thin_tracks, vec![[94.0, 0.0, 6.0, 50.0]]);
    assert_eq!(thin_thumbs, vec![[94.0, 0.0, 6.0, 25.0]]);
    let _ = &mut thin_world;

    let (mut none_world, entity) = bar_canvas("scrollbar-width: none;", HALF_ON_SCREEN);
    assert_eq!(painted_bars(&none_world), (vec![], vec![]));
    pointer_at(&mut none_world, [96.0, 12.0], &["LeftButton"]);
    assert!(
        canvas(&none_world, entity).scrollbar_grab.is_none(),
        "scrollbar-width: none bars must not capture pointer grabs"
    );
    pointer_at(&mut none_world, [96.0, 30.0], &["LeftButton"]);
    assert_eq!(offset_of(&none_world, entity, "#viewport"), [0.0, 0.0]);
}

#[test]
fn scrollbar_color_paints_custom_thumb_and_track_colors() {
    let (world, _) = bar_canvas("scrollbar-color: #ff0000 #00ff00;", HALF_ON_SCREEN);
    let draw_list = world.resource::<UIDrawList>();
    let approx = |c: [f32; 4], want: [f32; 4]| {
        (0..4).all(|i| (c[i] - want[i]).abs() < 0.01)
    };
    let tracks: Vec<[f32; 4]> = draw_list
        .rect_instances
        .iter()
        .filter(|rect| approx(rect.color, [0.0, 1.0, 0.0, 1.0]))
        .map(|rect| [rect.position[0], rect.position[1], rect.size[0], rect.size[1]])
        .collect();
    let thumbs: Vec<[f32; 4]> = draw_list
        .rect_instances
        .iter()
        .filter(|rect| approx(rect.color, [1.0, 0.0, 0.0, 1.0]))
        .map(|rect| [rect.position[0], rect.position[1], rect.size[0], rect.size[1]])
        .collect();
    assert_eq!(tracks, vec![[88.0, 0.0, 12.0, 50.0]]);
    assert_eq!(thumbs, vec![[88.0, 0.0, 12.0, 25.0]]);
}

#[test]
fn scrollbar_gutter_reserves_space_even_without_overflow() {
    let doc_stable = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; }
#viewport {
  width: 100px;
  height: 50px;
  overflow-y: auto;
  scrollbar-gutter: stable;
}
#child { width: 100%; height: 20px; }
</style></head><body><div id="viewport"><div id="child"></div></div></body></html>"#;
    let (world, entity) = input_canvas(doc_stable, 200, 200);
    let child_rect = element_rect(&world, entity, "child").unwrap();
    assert_rect(
        [child_rect.x, child_rect.y, child_rect.width.get(), child_rect.height.get()],
        [0.0, 0.0, 88.0, 20.0],
    );

    let doc_both = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; }
#viewport {
  width: 100px;
  height: 50px;
  overflow-y: auto;
  scrollbar-width: thin;
  scrollbar-gutter: stable both-edges;
}
#child { width: 100%; height: 20px; }
</style></head><body><div id="viewport"><div id="child"></div></div></body></html>"#;
    let (world, entity) = input_canvas(doc_both, 200, 200);
    let child_rect = element_rect(&world, entity, "child").unwrap();
    assert_rect(
        [child_rect.x, child_rect.y, child_rect.width.get(), child_rect.height.get()],
        [6.0, 0.0, 88.0, 20.0],
    );

    let doc_custom = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; }
#viewport {
  width: 100px;
  height: 50px;
  overflow-y: auto;
  scrollbar-gutter: stable;
}
#viewport::-acacia-scrollbar { width: 20px; }
#child { width: 100%; height: 20px; }
</style></head><body><div id="viewport"><div id="child"></div></div></body></html>"#;
    let (world, entity) = input_canvas(doc_custom, 200, 200);
    let child_rect = element_rect(&world, entity, "child").unwrap();
    assert_rect(
        [child_rect.x, child_rect.y, child_rect.width.get(), child_rect.height.get()],
        [0.0, 0.0, 80.0, 20.0],
    );
}

#[test]
fn thumb_drag_release_snaps_when_scroll_snap_type_is_set() {
    let snap_content = r#"<div style='position: relative; width: 80px; height: 200px; scroll-snap-align: none;'>
<div style='position: absolute; top: 0; width: 80px; height: 50px; scroll-snap-align: start;'></div>
<div style='position: absolute; top: 50px; width: 80px; height: 50px; scroll-snap-align: start;'></div>
<div style='position: absolute; top: 100px; width: 80px; height: 50px; scroll-snap-align: start;'></div>
<div style='position: absolute; top: 150px; width: 80px; height: 50px; scroll-snap-align: start;'></div>
</div>"#;
    let (mut world, entity) = bar_canvas("scroll-snap-type: y mandatory;", snap_content);
    // Track height = 50px, extent = 200px -> thumb clamped to 24px min-length, travel = 26px over 150px.
    pointer_at(&mut world, [94.0, 6.0], &["LeftButton"]);
    // Drag thumb by 15px -> ~86.54px (held off snap while dragging; nearest snap target is 100px).
    pointer_at(&mut world, [94.0, 21.0], &["LeftButton"]);
    let dragged = offset_of(&world, entity, "#viewport")[1];
    assert!(
        (dragged - 15.0 * 150.0 / 26.0).abs() < 0.05,
        "thumb drag should follow pointer freely until release, got {dragged}"
    );

    // Release pointer, then run motion frame so deferred snap settles to 100px.
    pointer_at(&mut world, [94.0, 21.0], &[]);
    ui_motion_frame_system(&mut world);
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 100.0]);
}

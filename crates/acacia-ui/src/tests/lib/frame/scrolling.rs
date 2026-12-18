#[test]
fn scrolling_moves_cached_paint_and_hit_targets_under_stationary_clip() {
    let document = r#"<!DOCTYPE html><html><head><style>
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
    step_ui_input(&mut world);

    {
        let state = canvas(&world, entity);
        assert_eq!(
            state.view().live_node(viewport).unwrap().state().scroll_offset,
            [0.0, 20.0]
        );
        assert!(
            state
                .view()
                .live_node(target)
                .unwrap()
                .state()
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
    let draw_list = world.resource::<UIDrawList>();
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
    acacia_ui_mount::test_support::take_extent_visits();

    for x in 21..25 {
        pointer_frame(&mut world, [x as f32, 20.0], &[]);
        ui_paint_system(&mut world);
    }
    assert_eq!(
        acacia_ui_mount::test_support::take_extent_visits(),
        0,
        "four pointer/paint frames with unchanged layout must visit no extent descendants"
    );

    wheel_at(&mut world, [20.0, 20.0], [0.0, -20.0]);
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 20.0]);
    assert_eq!(
        acacia_ui_mount::test_support::take_extent_visits(),
        0,
        "scrolling changes the offset without changing the unscrolled extent"
    );
}

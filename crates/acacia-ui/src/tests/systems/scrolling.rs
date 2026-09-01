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

    {
        let input = world.resource_mut::<acacia_input::InputResource>();
        input.drive_pointer([20.0, 20.0], &[] as &[&str]);
        input.raw_state.mouse.scroll_delta = [0.0, 1.0];
    }
    ui_input_system(&mut world);

    {
        let state = canvas(&world, entity);
        assert_eq!(state.dom.node(viewport).scroll_offset, [0.0, 20.0]);
        assert!(
            state
                .dom
                .node(target)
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
            .any(|batch| batch.scissor == Some([10, 10, 100, 50])),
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
        state.dom.node_mut(outer).scroll_offset = [3.0, 5.0];
        state.dom.node_mut(inner).scroll_offset = [7.0, 11.0];
        super::controls::absolute_layout_rect(state, target).expect("target layout")
    };

    assert_eq!([rect.x, rect.y], [43.0, 61.0]);
}

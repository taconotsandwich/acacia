use super::*;
fn element(id: &str, rect: [f32; 4]) -> DesignerElement {
    DesignerElement {
        id: id.to_string(),
        parent_id: None,
        tag: "panel".to_string(),
        rect,
        content_rect: rect,
        parent_content_rect: [0.0, 0.0, 960.0, 448.0],
        clip_rect: None,
        visible: true,
        can_accept_children: true,
        flex_row: false,
        position: DesignerPosition::Static,
        insets: [DesignerLength::Auto; 4],
        size: [DesignerLength::Auto; 2],
        paint_order: 1,
        depth: 1,
    }
}

#[test]
fn stage_transform_fits_zooms_and_maps_coordinates_cleanly() {
    let stage = StageTransform::fit([100.0, 50.0, 480.0, 448.0], [960.0, 448.0], 2.0, [20.0, -10.0]).unwrap();
    // Base fit is 0.5 (`480 / 960`); zoom 2.0 restores 1.0 canvas:host scale.
    assert!((stage.scale - 1.0).abs() < 1e-4);
    assert_eq!(stage.origin, [-220.0, -10.0]);

    let host_pt = stage.canvas_to_host([240.0, 30.0]);
    assert_eq!(stage.host_to_canvas(host_pt), [240.0, 30.0]);
    let host_rect = stage.canvas_rect_to_host([10.0, 20.0, 100.0, 50.0]);
    assert_eq!(host_rect, [-210.0, 10.0, 100.0, 50.0]);
}

#[test]
fn hit_test_picks_topmost_visible_element_and_respects_clip() {
    let mut parent = element("panel", [10.0, 10.0, 100.0, 100.0]);
    parent.paint_order = 1;
    parent.depth = 1;

    let mut clipped_child = element("clipped", [50.0, 50.0, 200.0, 40.0]);
    clipped_child.parent_id = Some("panel".into());
    clipped_child.clip_rect = Some([10.0, 10.0, 100.0, 100.0]);
    clipped_child.paint_order = 2;
    clipped_child.depth = 2;

    let mut hidden_top = element("hidden", [20.0, 20.0, 50.0, 50.0]);
    hidden_top.visible = false;
    hidden_top.paint_order = 3;
    hidden_top.depth = 2;

    let elements = vec![parent, clipped_child, hidden_top];
    assert_eq!(
        hit_test_elements(&elements, [75.0, 70.0]).map(|e| e.id.as_str()),
        Some("clipped")
    );
    // Beyond ancestor clip [10..110], `clipped` does not hit even inside [50..250].
    assert_eq!(hit_test_elements(&elements, [180.0, 70.0]), None);
    // Hidden element never blocks underlying sibling.
    assert_eq!(
        hit_test_elements(&elements, [30.0, 30.0]).map(|e| e.id.as_str()),
        Some("panel")
    );
}

#[test]
fn handle_hit_test_prioritizes_corners_over_edges_on_compact_boxes() {
    let rect = [100.0, 80.0, 12.0, 12.0];
    assert_eq!(ResizeHandle::hit_test(rect, [101.0, 81.0], 5.0), Some(ResizeHandle::Nw));
    assert_eq!(ResizeHandle::hit_test(rect, [112.0, 92.0], 5.0), Some(ResizeHandle::Se));
    assert_eq!(ResizeHandle::hit_test(rect, [106.0, 80.0], 4.0), Some(ResizeHandle::N));
    assert_eq!(ResizeHandle::hit_test(rect, [200.0, 200.0], 6.0), None);
}

#[test]
fn move_and_resize_styles_preserve_units_and_avoid_drift() {
    let static_btn = element("btn", [40.0, 60.0, 100.0, 32.0]);
    let move_static = compute_move_styles(&static_btn, 44.3, -12.2, DesignerModifiers::default());
    assert_eq!(
        move_static,
        vec![
            ("position".into(), "relative".into()),
            ("left".into(), "44px".into()),
            ("top".into(), "-12px".into()),
        ]
    );

    let mut abs_pct = element("badge", [96.0, 44.8, 192.0, 44.8]);
    abs_pct.position = DesignerPosition::Absolute;
    abs_pct.parent_content_rect = [0.0, 0.0, 960.0, 448.0];
    abs_pct.insets = [
        DesignerLength::Percent(10.0),
        DesignerLength::Percent(10.0),
        DesignerLength::Auto,
        DesignerLength::Auto,
    ];
    abs_pct.size = [DesignerLength::Percent(20.0), DesignerLength::Px(44.8)];
    let move_pct = compute_move_styles(&abs_pct, 96.0, 44.8, DesignerModifiers::default());
    assert_eq!(
        move_pct,
        vec![("left".into(), "20%".into()), ("top".into(), "20%".into())]
    );

    let resize_nw = compute_resize_styles(&abs_pct, ResizeHandle::Nw, -48.0, 10.2);
    assert_eq!(
        resize_nw,
        vec![
            ("width".into(), "25%".into()),
            ("height".into(), "35px".into()),
            ("left".into(), "5%".into()),
            ("top".into(), "12.28%".into()),
        ]
    );
}

#[test]
fn reorder_target_detects_before_after_and_blocks_descendant_cycles() {
    let mut root = element("root", [0.0, 0.0, 300.0, 200.0]);
    root.paint_order = 1;
    let mut first = element("first", [10.0, 10.0, 200.0, 40.0]);
    first.parent_id = Some("root".into());
    first.tag = "label".into();
    first.can_accept_children = false;
    first.paint_order = 2;
    let mut second = element("second", [10.0, 60.0, 200.0, 80.0]);
    second.parent_id = Some("root".into());
    second.paint_order = 3;
    let mut nested = element("nested", [20.0, 80.0, 100.0, 40.0]);
    nested.parent_id = Some("second".into());
    nested.tag = "button".into();
    nested.can_accept_children = false;
    nested.paint_order = 4;

    let elements = vec![root, first, second, nested];

    let before_first = find_reorder_target(&elements, "second", [50.0, 15.0]).unwrap();
    assert_eq!(before_first.target_id, "first");
    assert_eq!(before_first.position, DesignerDropPosition::Before);

    let into_second = find_reorder_target(&elements, "first", [150.0, 100.0]).unwrap();
    assert_eq!(into_second.target_id, "second");
    assert_eq!(into_second.position, DesignerDropPosition::Into);

    let after_nested = find_reorder_target(&elements, "first", [50.0, 115.0]).unwrap();
    assert_eq!(after_nested.target_id, "nested");
    assert_eq!(after_nested.position, DesignerDropPosition::After);

    // Dragging `second` onto its own descendant `nested` must be refused.
    assert!(find_reorder_target(&elements, "second", [40.0, 95.0]).is_none());
}

#[test]
fn controller_distinguishes_click_drag_and_escape_cancel() {
    let stage = StageTransform::fit([0.0, 0.0, 960.0, 448.0], [960.0, 448.0], 1.0, [0.0, 0.0]).unwrap();
    let card = element("card", [100.0, 100.0, 120.0, 60.0]);
    let elements = vec![card];

    let mut controller = DesignerController::default();
    assert_eq!(
        controller.press_primary(&elements, "", stage, [150.0, 120.0]),
        DesignerPressAction::Consumed {
            select_now: Some("card".into())
        }
    );
    assert_eq!(
        controller.release_primary(stage, [151.0, 121.0], DesignerModifiers::default()),
        Some(DesignerCommit::Select(Some("card".into())))
    );

    // Dragging > 4px moves `card`; cancelling drops uncommitted changes.
    assert_eq!(
        controller.press_primary(&elements, "card", stage, [150.0, 120.0]),
        DesignerPressAction::Consumed { select_now: None }
    );
    let overlay = controller.move_pointer(&elements, "card", stage, [190.0, 150.0], DesignerModifiers::default());
    assert_eq!(overlay.live_selection_rect, Some([140.0, 130.0, 120.0, 60.0]));
    assert!(controller.is_dragging());
    assert!(controller.cancel());
    assert!(!controller.is_dragging());
    assert_eq!(
        controller.release_primary(stage, [190.0, 150.0], DesignerModifiers::default()),
        None
    );

    // Dragging SE handle resizes cleanly.
    assert_eq!(
        controller.press_primary(&elements, "card", stage, [220.0, 160.0]),
        DesignerPressAction::Consumed { select_now: None }
    );
    let resize_overlay =
        controller.move_pointer(&elements, "card", stage, [260.0, 190.0], DesignerModifiers::default());
    assert_eq!(resize_overlay.live_selection_rect, Some([100.0, 100.0, 160.0, 90.0]));
    assert_eq!(
        controller.release_primary(stage, [260.0, 190.0], DesignerModifiers::default()),
        Some(DesignerCommit::StyleUpdates {
            element_id: "card".into(),
            properties: vec![("width".into(), "160px".into()), ("height".into(), "90px".into())],
            label: "Resize UI element".into(),
        })
    );
}

#[test]
fn stage_rect_multiplies_reference_by_scale() {
    let stage = StageTransform::fit([0.0, 0.0, 960.0, 448.0], [960.0, 448.0], 1.0, [0.0, 0.0]).unwrap();
    assert_eq!(stage.stage_rect(), [0.0, 0.0, 960.0, 448.0]);
}

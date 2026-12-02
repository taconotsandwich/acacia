use super::*;
#[test]
fn selection_highlight_emits_four_edge_rects_in_layout_space() {
    let mut builder = DrawListBuilder::new();
    let rgba = [1.0, 0.5, 0.25, 0.9];
    let color = acacia_core::Color::new(rgba[0], rgba[1], rgba[2], rgba[3]);
    push_selection_highlight(&mut builder, [10.0, 20.0, 80.0, 48.0], color, 2.0);
    let list = builder.finish(&mut UiGradientRamps::new());

    assert_eq!(list.rect_instances.len(), 4);
    assert!(list.rect_instances.iter().all(|rect| rect.color == rgba));
    // Top and bottom span the full width; left and right fill the inner
    // height so no corner is double-blended.
    assert_eq!(list.rect_instances[0].position, [10.0, 20.0]);
    assert_eq!(list.rect_instances[0].size, [80.0, 2.0]);
    assert_eq!(list.rect_instances[1].position, [10.0, 66.0]);
    assert_eq!(list.rect_instances[1].size, [80.0, 2.0]);
    assert_eq!(list.rect_instances[2].position, [10.0, 22.0]);
    assert_eq!(list.rect_instances[2].size, [2.0, 44.0]);
    assert_eq!(list.rect_instances[3].position, [88.0, 22.0]);
    assert_eq!(list.rect_instances[3].size, [2.0, 44.0]);
}

#[test]
fn selection_highlight_skips_degenerate_geometry() {
    let mut zero_width = DrawListBuilder::new();
    push_selection_highlight(&mut zero_width, [0.0, 0.0, 0.0, 10.0], acacia_core::Color::WHITE, 2.0);
    assert!(zero_width.finish(&mut UiGradientRamps::new()).rect_instances.is_empty());

    let mut zero_thickness = DrawListBuilder::new();
    push_selection_highlight(
        &mut zero_thickness,
        [0.0, 0.0, 10.0, 10.0],
        acacia_core::Color::WHITE,
        0.0,
    );
    assert!(
        zero_thickness
            .finish(&mut UiGradientRamps::new())
            .rect_instances
            .is_empty()
    );
}

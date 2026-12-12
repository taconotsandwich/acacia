// A derived box draws where its owner's children draw: `::before` ahead of
// them, `::after` behind them, and both inside the owner's clip. Nothing
// authors one yet, so the test derives them the way the style pass will.

/// A style that derives a solid `size`-square box of `color`.
fn derived_box_style(color: [f32; 3], size: f32) -> acacia_ui_style::ComputedStyle {
    acacia_ui_style::ComputedStyle {
        display: acacia_ui_style::Display::Block,
        content: acacia_ui_style::GeneratedContent::Text(String::from("x")),
        width: acacia_ui_style::LengthPercentageAuto::Px(size),
        height: acacia_ui_style::LengthPercentageAuto::Px(size),
        background_color: acacia_core::Color {
            r: color[0],
            g: color[1],
            b: color[2],
            a: 1.0,
        },
        ..acacia_ui_style::ComputedStyle::default()
    }
}

/// Where the first rect of `color` sits in the draw list.
fn rect_position(rects: &[acacia_ui_paint::UiRectInstance], color: [f32; 3]) -> usize {
    rects
        .iter()
        .position(|rect| {
            (rect.color[0] - color[0]).abs() < 0.01
                && (rect.color[1] - color[1]).abs() < 0.01
                && (rect.color[2] - color[2]).abs() < 0.01
        })
        .unwrap_or_else(|| panic!("a rect of {color:?} should be drawn"))
}

#[test]
fn derived_boxes_draw_around_their_owners_children() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#panel { display: flex; width: 200px; height: 60px; background-color: rgb(0, 0, 255); }
#child { width: 20px; height: 20px; background-color: rgb(0, 255, 0); }
</style></head><body><div id="panel"><div id="child"></div></div></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 300, 300);
    let panel = node_index(&world, entity, "#panel");

    {
        let store = world.resource_mut::<acacia_ui_mount::mounted::UiDocumentStore>();
        let state = store.get_mut(entity).expect("the canvas is mounted");
        let mut live = state.live_node_mut(panel).unwrap();
        assert!(live.reconcile_generated_box(
            acacia_ui_style::PseudoElement::Before,
            Some(derived_box_style([1.0, 0.0, 0.0], 10.0)),
        ));
        assert!(live.reconcile_generated_box(
            acacia_ui_style::PseudoElement::After,
            Some(derived_box_style([1.0, 1.0, 1.0], 10.0)),
        ));
    }
    ui_layout_system(&mut world);
    ui_paint_system(&mut world);

    let rects = &world.resource::<acacia_ui_paint::UiDrawList>().rect_instances;
    let before = rect_position(rects, [1.0, 0.0, 0.0]);
    let child = rect_position(rects, [0.0, 1.0, 0.0]);
    let after = rect_position(rects, [1.0, 1.0, 1.0]);
    assert!(
        before < child && child < after,
        "a derived box draws where a child of its owner draws: {before} < {child} < {after}"
    );

    // The derived boxes are laid out as the owner's first and last children,
    // so the authored child sits between them along the main axis.
    let store = world.resource::<acacia_ui_mount::mounted::UiDocumentStore>();
    let state = store.get(entity).expect("the canvas is mounted");
    let before_box = state
        .generated
        .get(panel, acacia_ui_style::PseudoElement::Before)
        .expect("derived");
    let after_box = state
        .generated
        .get(panel, acacia_ui_style::PseudoElement::After)
        .expect("derived");
    let before_layout = state.layout_tree.layout(before_box.taffy_node);
    let after_layout = state.layout_tree.layout(after_box.taffy_node);
    assert_eq!(before_layout.width, 10.0);
    assert_eq!(after_layout.width, 10.0);
    assert!(
        before_layout.x < after_layout.x,
        "`::before` is laid out ahead of `::after`"
    );
}

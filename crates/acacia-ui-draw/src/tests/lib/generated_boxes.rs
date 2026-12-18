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
fn rect_position(rects: &[acacia_ui_paint::UIRectInstance], color: [f32; 3]) -> usize {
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
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#panel { display: flex; width: 200px; height: 60px; background-color: rgb(0, 0, 255); }
#child { width: 20px; height: 20px; background-color: rgb(0, 255, 0); }
</style></head><body><div id="panel"><div id="child"></div></div></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 300, 300);
    let panel = node_index(&world, entity, "#panel");

    {
        let store = world.resource_mut::<acacia_ui_mount::mounted::UIDocumentStore>();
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

    let rects = &world.resource::<acacia_ui_paint::UIDrawList>().rect_instances;
    let before = rect_position(rects, [1.0, 0.0, 0.0]);
    let child = rect_position(rects, [0.0, 1.0, 0.0]);
    let after = rect_position(rects, [1.0, 1.0, 1.0]);
    assert!(
        before < child && child < after,
        "a derived box draws where a child of its owner draws: {before} < {child} < {after}"
    );

    // The derived boxes are laid out as the owner's first and last children,
    // so the authored child sits between them along the main axis.
    let store = world.resource::<acacia_ui_mount::mounted::UIDocumentStore>();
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

#[test]
fn pseudo_elements_paint_in_z_index_order_with_oof_hoisting_and_opacity() {
    let doc = r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; width: 200px; height: 200px; }
        #stage { position: relative; width: 200px; height: 200px; }
        #owner { width: 40px; height: 40px; margin-left: 50px; background-color: rgb(0, 0, 255); }
        #owner::before {
            content: "";
            position: absolute;
            left: 10px; top: 10px; width: 40px; height: 40px;
            z-index: -1;
            background-color: rgb(255, 0, 0);
        }
        #owner::after {
            content: "hi";
            position: absolute;
            left: 10px; top: 10px; width: 40px; height: 40px;
            z-index: 5;
            opacity: 0.5;
            background-color: rgb(0, 255, 0);
        }
        #middle {
            position: absolute;
            left: 10px; top: 10px; width: 40px; height: 40px;
            z-index: 1;
            background-color: rgb(255, 255, 0);
        }
    </style></head><body><div id="stage"><div id="owner"></div><div id="middle"></div></div></body></html>"#;
    let (mut world, _entity) = input_canvas(doc, 200, 200);
    ui_paint_system(&mut world);

    let draw_list = world.resource::<acacia_ui_paint::UIDrawList>();
    let rects = &draw_list.rect_instances;
    let neg_before = rect_position(rects, [1.0, 0.0, 0.0]);
    let owner_bg = rect_position(rects, [0.0, 0.0, 1.0]);
    let middle = rect_position(rects, [1.0, 1.0, 0.0]);
    let pos_after = rect_position(rects, [0.0, 1.0, 0.0]);

    // CSS 2.1 Appendix E order: Step 2 (z -1 ::before) < Step 3 (owner) < Step 7 (z 1 middle < z 5 ::after).
    assert!(
        neg_before < owner_bg && owner_bg < middle && middle < pos_after,
        "z-index order: before={neg_before} < owner={owner_bg} < middle={middle} < after={pos_after}"
    );
    // Hoisted `::before` sits at stage-relative (10, 10), not owner-relative (60, 10).
    assert_eq!(rects[neg_before].position, [10.0, 10.0]);
    // Translucent `::after` with both background and text isolates into a layer.
    assert!(
        !draw_list.layers.is_empty(),
        "translucent generated box with text + background isolates into a group layer"
    );
}

#[test]
fn visibility_hidden_generated_box_paints_nothing() {
    let doc = r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
        #panel { width: 100px; height: 60px; }
        #panel::before {
            content: "";
            display: block;
            width: 20px;
            height: 20px;
            background-color: rgb(255, 0, 0);
            filter: blur(4px);
            visibility: hidden;
        }
    </style></head><body><div id="panel"></div></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 160, 160);
    ui_paint_system(&mut world);

    let panel = node_index(&world, entity, "#panel");
    assert!(
        canvas(&world, entity)
            .generated
            .get(panel, acacia_ui_style::PseudoElement::Before)
            .is_some(),
        "visibility:hidden generated box still exists in layout"
    );
    let draw_list = world.resource::<acacia_ui_paint::UIDrawList>();
    assert!(
        draw_list.rect_instances.is_empty(),
        "visibility:hidden generated box must paint no rect"
    );
    assert!(
        draw_list.layers.is_empty(),
        "visibility:hidden generated box must emit no effect layer"
    );
}

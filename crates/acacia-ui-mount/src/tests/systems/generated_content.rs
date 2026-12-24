

#[test]
fn a_derived_box_holds_what_the_document_wrote_and_not_a_runtime_value() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#panel { display: flex; width: 200px; height: 60px; }
#panel::before { content: attr(data-label); }
</style></head><body><div id="panel" data-label="authored"></div></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 300, 300);
    let panel = node_index(&world, entity, "#panel");

    assert_eq!(
        derived_content(
            &world,
            entity,
            panel,
            acacia_ui_style::PseudoElement::Before
        ),
        holds("authored"),
        "an `attr()` is read against the element the rule was written on"
    );

    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        assert!(state.set_value_slot(world, panel, "data-label", "written at runtime"));
    });
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);

    assert_eq!(
        derived_content(
            &world,
            entity,
            panel,
            acacia_ui_style::PseudoElement::Before
        ),
        holds("authored"),
        "a value written at runtime is not an attribute a derived box reads"
    );
}

#[test]
fn an_element_no_rule_names_derives_no_box() {
    let (world, entity) = input_canvas(DERIVED_DOC, 300, 300);
    let plain = node_index(&world, entity, "#plain");
    let panel = node_index(&world, entity, "#panel");

    assert!(derived_content(
        &world,
        entity,
        plain,
        acacia_ui_style::PseudoElement::Before
    )
    .is_none());
    assert!(
        derived_content(&world, entity, panel, acacia_ui_style::PseudoElement::After).is_none(),
        "the slot the sheet says nothing about derives nothing either"
    );
}

#[test]
fn an_element_whose_boxes_the_inline_layout_formats_derives_none() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#para { width: 200px; font-size: 16px; }
#para::before, #inline::before { content: "mark"; }
</style></head><body><div id="para">authored <span id="inline">text</span></div></body></html>"#;
    let (world, entity) = input_canvas(doc, 300, 300);
    let para = node_index(&world, entity, "#para");

    let state = canvas(&world, entity);
    assert!(
        state.inline_layout.formats(para),
        "an element with text children hands its content to an inline context"
    );
    assert!(
        state
            .generated
            .get(para, acacia_ui_style::PseudoElement::Before)
            .is_none(),
        "the context owns the boxes there, so a derived one would have no \
         place among them"
    );

    let span = node_index(&world, entity, "#inline");
    assert!(
        state.inline_layout.formats(span),
        "an element inside a context contributes fragments rather than a box"
    );
    assert!(state
        .generated
        .get(span, acacia_ui_style::PseudoElement::Before)
        .is_none());
}

#[test]
fn a_derived_box_has_its_glyphs_placed_in_the_atlas() {
    let (world, entity) = input_canvas(DERIVED_DOC, 300, 300);
    let panel = node_index(&world, entity, "#panel");
    let state = canvas(&world, entity);
    let derived = state
        .generated
        .get(panel, acacia_ui_style::PseudoElement::Before)
        .expect("the rule derives a box");
    let shaped = derived.shaped.as_ref().expect("layout shaped what the box holds");

    let sizes: Vec<[f32; 2]> = shaped
        .lines
        .iter()
        .flat_map(|line| &line.glyphs)
        .map(|glyph| [glyph.width, glyph.height])
        .collect();
    assert_eq!(sizes.len(), 2, "one glyph each for A and B");
    assert!(
        sizes.iter().all(|&[width, height]| width > 0.0 && height > 0.0),
        "each glyph has a region in the atlas to be painted from: {sizes:?}"
    );
    assert!(
        derived.shape_key.is_some() && derived.atlas_key == derived.shape_key,
        "the box remembers the shape it placed, so it is placed once"
    );
}

/// A derived box has no element of its own to carry a mark, so the paint its
/// text needs once a layout pass shapes it again is asked for on its owner.
#[test]
fn a_derived_text_shaped_again_marks_its_owner_for_paint() {
    // The box is sized against the viewport and its owner is not, so a resize
    // shapes the box's text for another width and leaves the owner's own box
    // where it was.
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#panel { width: 40px; height: 40px; font-size: 16px; }
#panel::before { content: "AB AB AB AB AB AB"; position: absolute; left: 0; top: 0; width: 50%; }
</style></head><body><div id="panel"></div></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 300, 300);
    let panel = node_index(&world, entity, "#panel");
    let shaped_for = |world: &World| {
        canvas(world, entity)
            .generated
            .get(panel, acacia_ui_style::PseudoElement::Before)
            .expect("the rule derives a box")
            .shape_key
            .clone()
            .expect("layout shaped what the box holds")
    };
    let waits_for_paint = |world: &World| {
        let state = canvas(world, entity);
        UIWorldViews::new(world)
            .tree(&state)
            .dirty(panel)
            .contains(DirtyFlags::PAINT_DIRTY)
    };
    let before = shaped_for(&world);
    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        state.clear_dirty(world, panel, DirtyFlags::PAINT_DIRTY);
    });
    assert!(!waits_for_paint(&world));

    world.resource_mut::<acacia_window::WindowState>().width = 200;
    ui_frame_context_system(&mut world);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);

    assert!(shaped_for(&world) != before, "the resize shapes the text for another width");
    assert!(waits_for_paint(&world));
}

#[test]
fn pseudo_elements_participate_in_z_index_stacking_oof_hoisting_and_hit_testing() {
    let html = r#"
        <style>
            html, body { margin: 0; padding: 0; width: 300px; height: 200px; }
            #stage { position: relative; display: flow-root; width: 300px; height: 200px; }
            #owner {
                width: 40px; height: 40px; margin-left: 50px; margin-top: 50px;
                background-color: #333333;
            }
            #owner::before {
                content: "";
                position: absolute;
                left: 10px; top: 10px; width: 80px; height: 80px;
                z-index: 10;
                background-color: #ff0000;
            }
            #owner::after {
                content: "";
                position: absolute;
                left: 100px; top: 10px; width: 80px; height: 80px;
                z-index: -1;
                background-color: #0000ff;
            }
            #mid {
                position: absolute;
                left: 0; top: 0; width: 200px; height: 100px;
                z-index: 1;
                background-color: #00ff00;
            }
            #flex-host { display: flex; width: 100px; height: 40px; }
            #flex-host::before { content: ""; width: 20px; height: 20px; z-index: 5; }
        </style>
        <body>
            <div id="stage">
                <div id="owner"></div>
                <div id="mid"></div>
                <div id="flex-host"></div>
            </div>
        </body>
    "#;
    let (world, entity) = input_canvas(html, 300, 200);
    let state = canvas(&world, entity);
    let owner = node_index(&world, entity, "#owner");
    let mid = node_index(&world, entity, "#mid");
    let flex_host = node_index(&world, entity, "#flex-host");

    // `#owner::before` is hoisted to `#stage` (left:10, top:10, 80x80) with z-index 10 > `#mid` (z-index 1),
    // so clicking at (20, 20) hits `#owner::before` and attributes the hit to `#owner`.
    assert_eq!(
        crate::systems::hit_test::hit_test_canvas_at(&world, &state, [20.0, 20.0]),
        Some(owner),
        "positive z-index ::before wins over lower z-index sibling and attributes hit to owner"
    );

    // `#owner::after` is at (100, 10, 80x80) with z-index -1 < `#mid` (z-index 1),
    // so `#mid` wins at (120, 20).
    assert_eq!(
        crate::systems::hit_test::hit_test_canvas_at(&world, &state, [120.0, 20.0]),
        Some(mid),
        "negative z-index ::after sits behind sibling"
    );

    // Flex child `::before` with static position and z-index: 5 forms a stacking context.
    let flex_before = state
        .generated
        .get(flex_host, acacia_ui_style::PseudoElement::Before)
        .expect("flex ::before");
    assert!(crate::systems::geometry::stacking::generated_forms_stacking_context(
        &flex_before.computed_style,
        true
    ));
}

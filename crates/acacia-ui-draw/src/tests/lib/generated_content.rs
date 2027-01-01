// An authored `::before` or `::after` rule is what derives a box, and this is
// the pass that reads it: the style system asks the sheet for the slot, the
// layout system measures what the box holds, and the paint system draws it.
// What a box holds is settled by the document -- an `attr()` reads what the
// markup wrote and not what a runtime surface wrote over it.

#[test]
fn an_authored_rule_derives_a_box_that_is_measured_shaped_and_drawn() {
    let (mut world, entity) = input_canvas(DERIVED_DOC, 300, 300);
    let panel = node_index(&world, entity, "#panel");
    ui_paint_system(&mut world);

    {
        let state = canvas(&world, entity);
        let generated_box = state
            .generated
            .get(panel, acacia_ui_style::PseudoElement::Before)
            .expect("the authored rule derives a box");
        assert_eq!(
            generated_box.computed_style.content,
            acacia_ui_style::GeneratedContent::Text(String::from("AB"))
        );

        let shaped = generated_box
            .shaped
            .as_ref()
            .expect("the box's text is shaped once the layout settles");
        let glyphs: usize = shaped.lines.iter().map(|line| line.glyphs.len()).sum();
        assert_eq!(glyphs, 2, "the box holds two characters");

        let layout = state.layout_tree.layout(generated_box.taffy_node);
        assert!(
            layout.width() > 0.0 && layout.height() > 0.0,
            "the box is sized by what it holds: {layout:?}"
        );
    }

    let drawn = world.resource::<acacia_ui_paint::UIDrawList>();
    assert!(
        drawn
            .text_instances
            .iter()
            .any(|instance| (instance.color[0] - 1.0).abs() < 0.01 && instance.color[1] < 0.01),
        "the box's glyphs are drawn, in the colour the rule gave the box"
    );
}

#[test]
fn a_derived_box_draws_its_text_inside_its_own_padding() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#panel { display: flex; width: 200px; height: 60px; font-size: 16px; }
#panel::before { content: "A"; padding-left: 30px; color: rgb(0, 0, 255); }
</style></head><body><div id="panel"></div></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 300, 300);
    let panel = node_index(&world, entity, "#panel");
    ui_paint_system(&mut world);

    let box_left = {
        let state = canvas(&world, entity);
        let generated_box = state
            .generated
            .get(panel, acacia_ui_style::PseudoElement::Before)
            .expect("the authored rule derives a box");
        state.layout_tree.layout(generated_box.taffy_node).x()
    };

    let drawn = world.resource::<acacia_ui_paint::UIDrawList>();
    let glyph = drawn
        .text_instances
        .iter()
        .find(|instance| instance.color[2] > 0.99 && instance.color[0] < 0.01)
        .expect("the box's glyph is drawn");
    assert!(
        glyph.position[0] >= box_left + 30.0,
        "a box holds its text rather than a child, so it is what puts the \
         text inside its padding: {} against {}",
        glyph.position[0],
        box_left + 30.0
    );
}

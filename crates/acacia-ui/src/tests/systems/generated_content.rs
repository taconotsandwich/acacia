// An authored `::before` or `::after` rule is what derives a box, and this is
// the pass that reads it: the style system asks the sheet for the slot, the
// layout system measures what the box holds, and the paint system draws it.
// What a box holds is settled by the document -- an `attr()` reads what the
// markup wrote and not what a runtime surface wrote over it.

/// A document whose panel derives a box before its authored child.
const DERIVED_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#panel { display: flex; width: 200px; height: 60px; font-size: 16px; }
#panel::before { content: "AB"; color: rgb(255, 0, 0); }
#plain { width: 20px; height: 20px; }
</style></head><body><div id="panel"><div id="plain"></div></div></body></html>"#;

/// What the box at `slot` on `owner` holds, when the style pass derived one.
fn derived_content(
    world: &World,
    entity: acacia_core::Entity,
    owner: u32,
    slot: acacia_ui_style::PseudoElement,
) -> Option<acacia_ui_style::GeneratedContent> {
    canvas(world, entity)
        .generated
        .get(owner, slot)
        .map(|derived| derived.computed_style.content.clone())
}

/// The text `content` names, as a value to compare a box's content against.
fn holds(text: &str) -> Option<acacia_ui_style::GeneratedContent> {
    Some(acacia_ui_style::GeneratedContent::Text(text.to_owned()))
}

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
            layout.width > 0.0 && layout.height > 0.0,
            "the box is sized by what it holds: {layout:?}"
        );
    }

    let drawn = world.resource::<acacia_ui_paint::UiDrawList>();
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
    let doc = r#"<html><head><style>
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
        state.layout_tree.layout(generated_box.taffy_node).x
    };

    let drawn = world.resource::<acacia_ui_paint::UiDrawList>();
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

#[test]
fn a_derived_box_holds_what_the_document_wrote_and_not_a_runtime_value() {
    let doc = r#"<html><head><style>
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

    {
        let store = world.resource_mut::<crate::mounted::UiDocumentStore>();
        let state = store.get_mut(entity).expect("the canvas is mounted");
        assert!(state.set_value_at(panel, "data-label", "written at runtime"));
    }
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
    let doc = r#"<html><head><style>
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

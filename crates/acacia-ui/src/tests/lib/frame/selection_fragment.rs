// What a field has selected is a fragment of it, not a node, and `::selection`
// is the one rule that styles a fragment. These tests hold the two halves of
// that to what the field actually paints: the fill behind the selected run and
// the colour of the glyphs inside it, both taken from the rule when an author
// wrote one and from the runtime's own when nobody did.

const FRAGMENT_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 240px; height: 28px; color: #ff0000; }
#f::selection { background-color: #00ff00; color: #0000ff; }
</style></head><body><input id="f" type="text"></input></body></html>"#;

const UNSTYLED_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 240px; height: 28px; color: #ff0000; }
</style></head><body><input id="f" type="text"></input></body></html>"#;

/// Extend the field's selection `count` characters to the left of the caret and
/// paint, which is the shortest way to a field with a run selected in it.
fn select_back(world: &mut World, count: usize) {
    for _ in 0..count {
        tap_keys(world, &["ShiftLeft"], &["ArrowLeft"]);
    }
    placeholder_frame(world);
}

/// How many glyphs the field painted in `color`.
fn glyphs_colored(world: &World, entity: acacia_core::Entity, node: acacia_core::Entity, color: [f32; 4]) -> usize {
    node_glyphs(world, entity, node)
        .iter()
        .filter(|glyph| glyph.color == color)
        .count()
}

#[test]
fn a_selection_rule_replaces_the_fill_the_runtime_would_have_drawn() {
    let (mut world, entity, input) = field_holding(FRAGMENT_DOC, "hello");
    select_back(&mut world, 2);

    let rects = control_rects(&world, entity, input);
    let highlight = rects.first().expect("a selected run is filled");

    assert_eq!(
        highlight.color,
        [0.0, 1.0, 0.0, 1.0],
        "the fill is the one the rule declared"
    );
}

#[test]
fn a_field_no_rule_names_keeps_the_fill_the_runtime_brought() {
    let (mut world, entity, input) = field_holding(UNSTYLED_DOC, "hello");
    select_back(&mut world, 2);

    let rects = control_rects(&world, entity, input);
    let highlight = rects.first().expect("a selected run is filled");

    assert!(
        highlight.color[3] < 1.0 && highlight.color[2] > highlight.color[0],
        "the runtime's own translucent blue is left alone, got {:?}",
        highlight.color
    );
}

#[test]
fn the_selected_glyphs_are_drawn_in_the_colour_the_rule_declared() {
    let (mut world, entity, input) = field_holding(FRAGMENT_DOC, "hello");
    select_back(&mut world, 2);

    assert_eq!(
        glyphs_colored(&world, entity, input, [0.0, 0.0, 1.0, 1.0]),
        2,
        "exactly the selected glyphs take the rule's colour"
    );
    assert_eq!(
        glyphs_colored(&world, entity, input, [1.0, 0.0, 0.0, 1.0]),
        3,
        "the rest of the text keeps the element's colour"
    );
}

#[test]
fn a_caret_selects_nothing_so_every_glyph_keeps_the_element_colour() {
    let (world, entity, input) = field_holding(FRAGMENT_DOC, "hello");

    assert_eq!(
        glyphs_colored(&world, entity, input, [1.0, 0.0, 0.0, 1.0]),
        5,
        "a field with a caret and no selected run paints one colour"
    );
}

#[test]
fn a_field_with_no_rule_paints_its_selected_glyphs_like_the_rest() {
    let (mut world, entity, input) = field_holding(UNSTYLED_DOC, "hello");
    select_back(&mut world, 2);

    assert_eq!(
        glyphs_colored(&world, entity, input, [1.0, 0.0, 0.0, 1.0]),
        5,
        "a rule that declared no colour leaves one run of text"
    );
}

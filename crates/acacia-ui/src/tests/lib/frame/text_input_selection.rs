// A field's caret and what it has selected are one state. A press collapses it
// where the pointer landed, holding the button drags the other end out of that
// press, and shifted navigation moves the same end from the keyboard. These
// tests close the loop between the two directions of the mapping: the position
// a click names is read back from the caret the field painted, so a caret that
// paints in one place and hits in another fails here.

const SELECTION_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 240px; height: 28px; color: #ff0000; }
</style></head><body><input id="f" type="text"></input></body></html>"#;

const HINT_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 240px; height: 28px; color: #ff0000; }
</style></head><body><input id="f" type="text" placeholder="NAME"></input></body></html>"#;

const WORD_MODIFIER: &str = if cfg!(target_os = "macos") {
    "AltLeft"
} else {
    "ControlLeft"
};

/// A focused field holding `value`, painted once so its display text is shaped
/// and its caret has geometry a click can aim at.
fn field_holding(doc: &str, value: &str) -> (World, acacia_core::Entity, acacia_core::Entity) {
    let (mut world, entity) = input_canvas(doc, 300, 100);
    let input = node_index(&world, entity, "#f");
    pointer_frame(&mut world, IN_FIELD, &["LeftButton"]);
    pointer_frame(&mut world, IN_FIELD, &[]);
    if !value.is_empty() {
        type_frame(&mut world, IN_FIELD, value);
        // `pointer_frame` drives only the pointer, so the typed text has to be
        // cleared by a keyboard frame or the next press commits it twice.
        key_frame(&mut world, IN_FIELD, &[]);
    }
    placeholder_frame(&mut world);
    (world, entity, input)
}

/// Tap `keys` for one frame and release them, holding `held` across both, so the
/// next tap of the same key registers a fresh press edge.
fn tap_keys(world: &mut World, held: &[&str], keys: &[&str]) {
    let mut pressed: Vec<&str> = held.to_vec();
    pressed.extend_from_slice(keys);
    key_frame(world, IN_FIELD, &pressed);
    key_frame(world, IN_FIELD, held);
}

/// The rectangles a control paints on top of its box: the selection highlight,
/// or the caret when nothing is selected.
fn control_rects(
    world: &World,
    entity: acacia_core::Entity,
    node: acacia_core::Entity,
) -> Vec<acacia_ui_paint::UIRectInstance> {
    canvas(world, entity)
        .geometry_cache
        .get(node)
        .expect("painted control")
        .control_rects
        .clone()
}

/// The canvas x the field paints its caret at for `offset`: walk the caret there
/// with the keyboard and paint, so a click aimed here aims at what was shown.
/// The fixture text is ASCII, so one byte offset is one grapheme step.
fn caret_x_at(world: &mut World, entity: acacia_core::Entity, input: acacia_core::Entity, offset: usize) -> f32 {
    tap_keys(world, &[], &["Home"]);
    for _ in 0..offset {
        tap_keys(world, &[], &["ArrowRight"]);
    }
    assert_eq!(
        canvas(world, entity).selection(world).caret(),
        offset,
        "the caret should have walked to the offset the test asked for"
    );
    placeholder_frame(world);
    control_rects(world, entity, input)
        .last()
        .expect("a focused field paints a caret")
        .position[0]
}

#[test]
fn a_press_seats_the_caret_where_the_field_painted_it() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "abcdef");
    let x = caret_x_at(&mut world, entity, input, 3);
    tap_keys(&mut world, &[], &["End"]);
    assert_eq!(canvas(&world, entity).selection(&world).caret(), 6);

    pointer_frame(&mut world, [x, 14.0], &["LeftButton"]);
    let selection = canvas(&world, entity).selection(&world);
    assert_eq!(
        selection.caret(),
        3,
        "clicking where the caret painted should put the caret back there"
    );
    assert!(selection.is_empty(), "a plain press selects nothing");
    assert_eq!(
        canvas(&world, entity).direct_text_content(&world, input).as_deref(),
        Some("abcdef"),
        "placing a caret edits nothing"
    );
}

#[test]
fn a_press_outside_the_text_seats_the_caret_at_the_nearer_end() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "abcdef");
    pointer_frame(&mut world, [235.0, 14.0], &["LeftButton"]);
    assert_eq!(
        canvas(&world, entity).selection(&world).caret(),
        6,
        "a press past the end of the text belongs to the end of the text"
    );

    pointer_frame(&mut world, IN_FIELD, &[]);
    pointer_frame(&mut world, [0.0, 14.0], &["LeftButton"]);
    assert_eq!(canvas(&world, entity).selection(&world).caret(), 0);
    assert_eq!(
        canvas(&world, entity).direct_text_content(&world, input).as_deref(),
        Some("abcdef")
    );
}

#[test]
fn holding_the_button_drags_a_selection_out_of_the_press() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "abcdef");
    let start = caret_x_at(&mut world, entity, input, 1);
    let end = caret_x_at(&mut world, entity, input, 5);

    pointer_frame(&mut world, [start, 14.0], &["LeftButton"]);
    assert!(canvas(&world, entity).selection(&world).is_empty());
    pointer_frame(&mut world, [end, 14.0], &["LeftButton"]);
    let selection = canvas(&world, entity).selection(&world);
    assert_eq!(selection.anchor(), 1, "the press end stays where it landed");
    assert_eq!(selection.caret(), 5);
    assert_eq!(selection.range(), 1..5);

    // Dragging back past the anchor selects the other way round without moving
    // it, and releasing keeps what was dragged.
    let back = caret_x_at(&mut world, entity, input, 0);
    pointer_frame(&mut world, [start, 14.0], &["LeftButton"]);
    pointer_frame(&mut world, [back, 14.0], &["LeftButton"]);
    let selection = canvas(&world, entity).selection(&world);
    assert_eq!(selection.anchor(), 1);
    assert_eq!(selection.range(), 0..1);
    pointer_frame(&mut world, [back, 14.0], &[]);
    assert_eq!(canvas(&world, entity).selection(&world).range(), 0..1);
    assert_eq!(
        canvas(&world, entity).direct_text_content(&world, input).as_deref(),
        Some("abcdef"),
        "dragging a selection edits nothing"
    );
}

#[test]
fn shifted_navigation_extends_the_selection_and_typing_replaces_it() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "abcdef");
    assert_eq!(canvas(&world, entity).selection(&world).caret(), 6);

    tap_keys(&mut world, &["ShiftLeft"], &["ArrowLeft"]);
    tap_keys(&mut world, &["ShiftLeft"], &["ArrowLeft"]);
    let selection = canvas(&world, entity).selection(&world);
    assert_eq!(
        selection.anchor(),
        6,
        "shift leaves the anchor where it was"
    );
    assert_eq!(selection.range(), 4..6);
    assert_eq!(
        canvas(&world, entity).direct_text_content(&world, input).as_deref(),
        Some("abcdef"),
        "selecting edits nothing"
    );

    type_frame(&mut world, IN_FIELD, "Z");
    let state = canvas(&world, entity);
    assert_eq!(
        state.direct_text_content(&world, input).as_deref(),
        Some("abcdZ"),
        "typing replaces the selected range rather than inserting beside it"
    );
    assert_eq!(state.selection(&world).caret(), 5);
    assert!(state.selection(&world).is_empty());
}

#[test]
fn an_unshifted_arrow_collapses_a_selection_to_the_edge_it_points_at() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "abcdef");
    tap_keys(&mut world, &["ShiftLeft"], &["ArrowLeft"]);
    tap_keys(&mut world, &["ShiftLeft"], &["ArrowLeft"]);
    assert_eq!(canvas(&world, entity).selection(&world).range(), 4..6);

    tap_keys(&mut world, &[], &["ArrowLeft"]);
    let selection = canvas(&world, entity).selection(&world);
    assert!(selection.is_empty());
    assert_eq!(
        selection.caret(),
        4,
        "a leftwards arrow collapses to the start of the range, not one step past it"
    );
    assert_eq!(
        canvas(&world, entity).direct_text_content(&world, input).as_deref(),
        Some("abcdef")
    );
}

#[test]
fn a_shifted_press_extends_from_the_caret_the_field_already_had() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "abcdef");
    let x = caret_x_at(&mut world, entity, input, 2);
    tap_keys(&mut world, &[], &["End"]);

    // Shift held across the press, the same modifier shifted navigation reads.
    key_frame(&mut world, IN_FIELD, &["ShiftLeft"]);
    pointer_frame(&mut world, [x, 14.0], &["LeftButton"]);
    let selection = canvas(&world, entity).selection(&world);
    assert_eq!(selection.anchor(), 6, "a shifted press keeps the anchor");
    assert_eq!(selection.range(), 2..6);
    assert_eq!(
        canvas(&world, entity).direct_text_content(&world, input).as_deref(),
        Some("abcdef")
    );
}

#[test]
fn a_selected_range_paints_a_translucent_highlight_and_no_caret() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "abcdef");
    let start = caret_x_at(&mut world, entity, input, 1);
    let end = caret_x_at(&mut world, entity, input, 5);
    assert_eq!(
        control_rects(&world, entity, input).len(),
        1,
        "a plain caret paints only itself"
    );

    pointer_frame(&mut world, [start, 14.0], &["LeftButton"]);
    pointer_frame(&mut world, [end, 14.0], &["LeftButton"]);
    placeholder_frame(&mut world);

    let rects = control_rects(&world, entity, input);
    assert_eq!(
        rects.len(),
        1,
        "a selected range paints its highlight and no caret over it"
    );
    let highlight = rects[0];
    assert!(
        (highlight.position[0] - start).abs() < 0.5,
        "the highlight starts at the anchor's caret position"
    );
    assert!(
        (highlight.size[0] - (end - start)).abs() < 0.5,
        "the highlight spans exactly the selected text"
    );
    assert!(
        highlight.color[3] > 0.0 && highlight.color[3] < 1.0,
        "the glyphs have to read through the highlight"
    );

    pointer_frame(&mut world, [end, 14.0], &[]);
    tap_keys(&mut world, &[], &["End"]);
    placeholder_frame(&mut world);
    let rects = control_rects(&world, entity, input);
    assert_eq!(rects.len(), 1, "a collapsed selection paints its caret again");
    let caret = rects[0];
    assert_eq!(
        highlight.position[1], caret.position[1],
        "highlight and caret stand in one line box"
    );
    assert_eq!(highlight.size[1], caret.size[1]);
}

#[test]
fn a_press_on_a_field_showing_its_hint_seats_the_caret_at_the_start() {
    let (mut world, entity, input) = field_holding(HINT_DOC, "");
    assert!(
        !node_glyphs(&world, entity, input).is_empty(),
        "the hint is painted, so there is a shape a click could hit"
    );

    pointer_frame(&mut world, [120.0, 14.0], &["LeftButton"]);
    let selection = canvas(&world, entity).selection(&world);
    assert_eq!(
        selection.caret(),
        0,
        "a hint is displayed rather than held, so it holds no caret positions"
    );
    assert!(selection.is_empty());
    assert_eq!(canvas(&world, entity).direct_text_content(&world, input), None);
}

#[test]
fn a_field_paints_its_caret_and_highlight_over_the_line_it_stands_in() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "abcdef");
    select_all(&mut world);
    placeholder_frame(&mut world);
    let box_rect = canvas(&world, entity)
        .layout_rect(&world, input)
        .expect("a laid out field");
    let rects = control_rects(&world, entity, input);
    let glyph_top = node_glyphs(&world, entity, input)
        .iter()
        .map(|glyph| glyph.position[1])
        .fold(f32::INFINITY, f32::min);

    for rect in rects {
        assert!(
            rect.position[1] >= box_rect.y(),
            "a field paints nothing above its own box"
        );
        assert!(
            rect.position[1] + rect.size[1] <= box_rect.y() + box_rect.height(),
            "a field paints nothing below its own box: got {} in a box ending at {}",
            rect.position[1] + rect.size[1],
            box_rect.y() + box_rect.height()
        );
        assert!(
            rect.position[1] <= glyph_top,
            "the line box starts above the glyphs standing on its baseline"
        );
    }
}

#[test]
fn a_selection_the_keyboard_moves_is_published_once_it_settles() {
    let (mut world, entity, _) = field_holding(SELECTION_DOC, "abcdef");
    let cursor = world.resource::<acacia_events::EngineEventQueue>().next_cursor();
    tap_keys(&mut world, &["ShiftLeft"], &["ArrowLeft"]);
    assert_eq!(canvas(&world, entity).selection(&world).range(), 5..6);
    assert_eq!(
        change_count(&world, cursor, UIPropertyId::TEXT_SELECTION),
        1,
        "one shifted step moves the selection once"
    );

    let cursor = world.resource::<acacia_events::EngineEventQueue>().next_cursor();
    tap_keys(&mut world, &[], &["ArrowRight"]);
    assert!(canvas(&world, entity).selection(&world).is_empty());
    assert_eq!(
        change_count(&world, cursor, UIPropertyId::TEXT_SELECTION),
        1,
        "collapsing a selection moves it"
    );

    let cursor = world.resource::<acacia_events::EngineEventQueue>().next_cursor();
    tap_keys(&mut world, &[], &["End"]);
    assert_eq!(
        change_count(&world, cursor, UIPropertyId::TEXT_SELECTION),
        0,
        "a caret already at the end moves nowhere"
    );
}

#[test]
fn typing_over_a_selection_publishes_the_text_alone() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "abcdef");
    tap_keys(&mut world, &["ShiftLeft"], &["ArrowLeft"]);
    let cursor = world.resource::<acacia_events::EngineEventQueue>().next_cursor();
    type_frame(&mut world, IN_FIELD, "z");
    key_frame(&mut world, IN_FIELD, &[]);
    assert_eq!(
        canvas(&world, entity).direct_text_content(&world, input).as_deref(),
        Some("abcdez")
    );
    assert_eq!(action_count(&world, cursor, (UIEventId::Input, UIEventPhase::End)), 1);
    assert_eq!(
        change_count(&world, cursor, UIPropertyId::TEXT),
        0,
        "typing is an edit, committed only on Enter or blur"
    );
    assert_eq!(
        change_count(&world, cursor, UIPropertyId::TEXT_SELECTION),
        0,
        "the caret an edit moves is reported by the text input"
    );
}

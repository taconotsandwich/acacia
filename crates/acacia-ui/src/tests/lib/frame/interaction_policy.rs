// What a document may say about the pointer: which boxes it may reach, and what
// it may select once it is there. Both policies are authored in style and read
// while routing, so these tests drive real frames rather than calling the
// policies directly -- an accepted value that no route consults would pass a
// parser test and fail here.

const NO_SELECT_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 240px; height: 28px; color: #ff0000; user-select: none; }
</style></head><body><input id="f" type="text"></input></body></html>"#;

const PANEL_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#panel { width: 260px; height: 40px; display: flex; user-select: none; }
#f { width: 240px; height: 28px; color: #ff0000; }
</style></head><body><div id="panel"><input id="f" type="text"></input></div></body></html>"#;

const SELECT_ALL_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 240px; height: 28px; color: #ff0000; user-select: all; }
</style></head><body><input id="f" type="text"></input></body></html>"#;

const SELECT_TEXT_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 240px; height: 28px; color: #ff0000; user-select: text; }
</style></head><body><input id="f" type="text"></input></body></html>"#;

/// Press at the offset `from` and drag to the offset `to`, reporting what the
/// field has selected at the end of the drag.
fn drag_between(
    world: &mut World,
    entity: acacia_core::Entity,
    input: acacia_core::Entity,
    from: usize,
    to: usize,
) -> acacia_text::TextSelection {
    let start = caret_x_at(world, entity, input, from);
    let end = caret_x_at(world, entity, input, to);
    pointer_frame(world, [start, 14.0], &["LeftButton"]);
    pointer_frame(world, [end, 14.0], &["LeftButton"]);
    canvas(world, entity).selection(world)
}

#[test]
fn a_field_that_refuses_selection_still_takes_text_and_seats_a_caret() {
    let (mut world, entity, input) = field_holding(NO_SELECT_DOC, "abcdef");
    assert_eq!(
        canvas(&world, entity).direct_text_content(&world, input).as_deref(),
        Some("abcdef"),
        "refusing selection is not refusing editing"
    );

    let selection = drag_between(&mut world, entity, input, 1, 5);
    assert!(
        selection.is_empty(),
        "the pointer grows no range where selection is refused"
    );
    assert_eq!(
        selection.caret(),
        1,
        "the press still seats the caret where it landed"
    );
}

#[test]
fn a_field_selects_its_text_inside_a_panel_that_refuses_selection() {
    let (mut world, entity, input) = field_holding(PANEL_DOC, "abcdef");
    let selection = drag_between(&mut world, entity, input, 1, 5);
    assert_eq!(
        selection.range(),
        1..5,
        "`user-select` does not inherit, and `auto` on an editable field is `contain`"
    );
}

#[test]
fn one_press_takes_the_whole_value_where_selection_is_all() {
    let (mut world, entity, input) = field_holding(SELECT_ALL_DOC, "abcdef");
    let start = caret_x_at(&mut world, entity, input, 1);
    pointer_frame(&mut world, [start, 14.0], &["LeftButton"]);
    assert_eq!(
        canvas(&world, entity).selection(&world).range(),
        0..6,
        "one press takes everything the field holds"
    );

    let end = caret_x_at(&mut world, entity, input, 5);
    pointer_frame(&mut world, [end, 14.0], &["LeftButton"]);
    assert_eq!(
        canvas(&world, entity).selection(&world).range(),
        0..6,
        "holding the button does not whittle it back down"
    );
}

#[test]
fn a_field_that_says_text_selects_exactly_as_one_that_says_nothing_does() {
    let (mut world, entity, input) = field_holding(SELECT_TEXT_DOC, "abcdef");
    let stated = drag_between(&mut world, entity, input, 1, 5);
    assert_eq!(stated.range(), 1..5);

    let (mut world, entity, input) = field_holding(SELECTION_DOC, "abcdef");
    let initial = drag_between(&mut world, entity, input, 1, 5);
    assert_eq!(
        initial, stated,
        "`auto` is what the content is, and a field's content is text"
    );
}

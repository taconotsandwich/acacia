// What the keys choose in a closed select: Home and End go to the first and
// last option, and typing a letter goes to the next option it starts, so the
// same letter again moves on through the options that start with it.

use super::*;

/// A closed select of four options, three of them starting with "a".
const PAGE: &str = concat!(
    r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
select { width: 100px; height: 20px; }
</style></head><body><select id="pick">"#,
    r#"<option value="alpha">Alpha</option><option value="avocado">Avocado</option>"#,
    r#"<option value="banana">Banana</option><option value="apricot">Apricot</option>"#,
    r#"</select></body></html>"#,
);

/// The position of the option the select has chosen.
fn chosen(world: &World, canvas: acacia_core::Entity) -> Option<i64> {
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    state
        .selection_at(world, state.find_authored_node(world, "pick").unwrap())
        .index
}

#[test]
fn end_and_home_choose_the_last_and_the_first_option() {
    let (mut world, canvas) = navigation_world(PAGE);
    tab_key(&mut world);
    assert_eq!(chosen(&world, canvas), Some(0));

    tap_key(&mut world, &[], "End");
    assert_eq!(chosen(&world, canvas), Some(3));
    tap_key(&mut world, &[], "Home");
    assert_eq!(chosen(&world, canvas), Some(0));
}

#[test]
fn the_same_letter_again_moves_on_to_the_next_option_it_starts() {
    let (mut world, canvas) = navigation_world(PAGE);
    tab_key(&mut world);
    assert_eq!(chosen(&world, canvas), Some(0));

    for expected in [1, 3, 0] {
        type_text(&mut world, PRIMARY_WINDOW_ID, "a");
        assert_eq!(
            chosen(&world, canvas),
            Some(expected),
            "typing \"a\" again goes past what it chose last, over Banana"
        );
    }
}

#[test]
fn arrow_up_with_no_initial_selection_moves_to_the_last_option() {
    let multiple = PAGE.replace("<select id=\"pick\">", "<select id=\"pick\" multiple>");
    let (mut world, canvas) = navigation_world(&multiple);
    tab_key(&mut world);
    assert_eq!(chosen(&world, canvas), None);

    tap_key(&mut world, &[], "ArrowUp");
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    let select = state.find_authored_node(&world, "pick").unwrap();
    let active = world
        .get::<acacia_ui_mount::components::UIControlState>(select)
        .and_then(|state| state.select.active.clone());
    assert_eq!(active, Some(acacia_ui_mount::UISelectionKey::Text("apricot".into())));
}

// Moving focus by name. A script asks for the move a key makes, so the two are
// answered from the one order: the pages here are the ones the keys are tested
// against, walked again through the presentation surface.

/// Ask the presentation surface to move focus, the way a script does, and
/// report where it landed.
pub(super) fn move_focus(
    world: &mut World,
    canvas: acacia_core::Entity,
    direction: acacia_ui_api::UiFocusDirection,
) -> Option<acacia_ui_api::UiElementId> {
    let resources = world.resources();
    let mut stream = resources.borrow_mut::<UiActionStream>();
    let mut store = resources
        .borrow_mut::<UiDocumentStore>()
        .expect("the world should hold a document store");
    let state = store.get_mut(canvas).expect("the canvas is mounted");
    crate::move_presentation_focus(state, stream.as_deref_mut(), canvas, direction)
}

/// Walk `directions` through the presentation surface, reporting where focus
/// sat after each one.
pub(super) fn walk_by_name(
    world: &mut World,
    canvas: acacia_core::Entity,
    directions: &[acacia_ui_api::UiFocusDirection],
) -> Vec<Option<u32>> {
    directions
        .iter()
        .map(|&direction| {
            move_focus(world, canvas, direction);
            focused(world, canvas)
        })
        .collect()
}

#[test]
fn a_named_move_takes_the_place_an_element_named_and_skips_what_was_written_out() {
    let (mut world, canvas) = navigation_world(TAB_PAGE);
    let one = node_index(&world, canvas, "#one");
    let three = node_index(&world, canvas, "#three");
    let promoted = node_index(&world, canvas, "#promoted");
    let skipped = node_index(&world, canvas, "#skipped");

    let walked = walk_by_name(
        &mut world,
        canvas,
        &[acacia_ui_api::UiFocusDirection::Next; 4],
    );
    assert_eq!(
        walked,
        vec![Some(promoted), Some(one), Some(three), Some(promoted)],
        "the element naming a place should come first however late it was written, \
         and the walk should wrap"
    );
    assert!(
        !walked.contains(&Some(skipped)),
        "a named move should never land on an element written out of the walk"
    );
}

#[test]
fn a_named_move_stays_inside_an_open_dialog() {
    let (mut world, canvas) = navigation_world(MODAL_TABS);
    let page = node_index(&world, canvas, "#page");
    let cancel = node_index(&world, canvas, "#cancel");
    let ok = node_index(&world, canvas, "#ok");

    assert_eq!(
        focused(&world, canvas),
        None,
        "nothing has been routed yet, so the walk starts from nowhere"
    );
    let walked = walk_by_name(
        &mut world,
        canvas,
        &[acacia_ui_api::UiFocusDirection::Next; 3],
    );
    assert_eq!(
        walked,
        vec![Some(cancel), Some(ok), Some(cancel)],
        "a named move should enter the walk at the dialog's start rather than the \
         document's, and off its end should come back there"
    );
    assert!(
        !walked.contains(&Some(page)),
        "a named move should no more leave an open dialog than a key does"
    );
}

#[test]
fn a_named_move_with_one_element_to_reach_is_no_move_at_all() {
    let (mut world, canvas) = navigation_world(
        r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#only { width: 50px; height: 40px; }
</style></head><body><div id="only" focusable></div><div id="plain"></div></body></html>"#,
    );
    let only = node_index(&world, canvas, "#only");

    assert!(
        move_focus(&mut world, canvas, acacia_ui_api::UiFocusDirection::Next).is_some(),
        "the first move should enter the walk"
    );
    assert_eq!(focused(&world, canvas), Some(only));

    world.resource_mut::<UiActionStream>().begin_frame();
    assert_eq!(
        move_focus(&mut world, canvas, acacia_ui_api::UiFocusDirection::Next),
        None,
        "wrapping onto the element that already holds focus is not a move"
    );
    assert!(
        focus_kinds(&world).is_empty(),
        "a move that did not happen publishes nothing"
    );
}

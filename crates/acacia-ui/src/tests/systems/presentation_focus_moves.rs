// Moving focus by name. A script asks for the move a key makes, so the two are
// answered from the one order: the pages here are the ones the keys are tested
// against, walked again through the presentation surface.

/// Ask the presentation surface to move focus, the way a script does, and
/// report where it landed.
fn move_focus(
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
fn walk_by_name(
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
fn a_named_direction_lands_where_the_arrow_key_lands() {
    use acacia_ui_api::UiFocusDirection::{Down, Left, Right, Up};

    let (mut typed, canvas) = navigation_world(GRID_PAGE);
    click_at(&mut typed, AT_B);
    let by_key: Vec<Option<u32>> = ["ArrowLeft", "ArrowDown", "ArrowRight", "ArrowUp"]
        .iter()
        .map(|key| {
            tap_key(&mut typed, &[], key);
            focused(&typed, canvas)
        })
        .collect();

    let (mut asked, canvas) = navigation_world(GRID_PAGE);
    click_at(&mut asked, AT_B);
    let by_name = walk_by_name(&mut asked, canvas, &[Left, Down, Right, Up]);

    let a = node_index(&asked, canvas, "#a");
    let b = node_index(&asked, canvas, "#b");
    let c = node_index(&asked, canvas, "#c");
    let d = node_index(&asked, canvas, "#d");
    assert_eq!(
        by_name,
        vec![Some(a), Some(c), Some(d), Some(b)],
        "a named direction should reach the nearest element that way"
    );
    assert_eq!(
        by_name, by_key,
        "the same document should answer a script and a key the same way"
    );
}

#[test]
fn a_named_direction_takes_the_direction_the_author_wrote() {
    let (mut world, canvas) = navigation_world(GRID_PAGE);
    let a = node_index(&world, canvas, "#a");
    let d = node_index(&world, canvas, "#d");

    click_at(&mut world, AT_B);
    move_focus(&mut world, canvas, acacia_ui_api::UiFocusDirection::Left);
    assert_eq!(
        focused(&world, canvas),
        Some(a),
        "the walk should start at a"
    );

    move_focus(&mut world, canvas, acacia_ui_api::UiFocusDirection::Right);
    assert_eq!(
        focused(&world, canvas),
        Some(d),
        "a named direction should go where the author sent it rather than to the \
         element beside it"
    );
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
fn a_named_move_reaches_past_a_field_the_arrow_key_belongs_to() {
    let (mut world, canvas) = navigation_world(SHARED_KEYS);
    let field = node_index(&world, canvas, "#field");
    let level = node_index(&world, canvas, "#level");

    click_at(&mut world, AT_TEXT_FIELD);
    tap_key(&mut world, &[], "ArrowRight");
    assert_eq!(
        focused(&world, canvas),
        Some(field),
        "an arrow in a field moves the caret, so the key should leave focus alone"
    );

    move_focus(&mut world, canvas, acacia_ui_api::UiFocusDirection::Right);
    assert_eq!(
        focused(&world, canvas),
        Some(level),
        "a command naming a direction is nobody else's key, so it should move focus \
         off the field the arrow belongs to"
    );
}

#[test]
fn a_named_move_publishes_the_pair_and_records_that_no_key_made_it() {
    let (mut world, canvas) = navigation_world(TAB_PAGE);
    let one = node_index(&world, canvas, "#one");
    let three = node_index(&world, canvas, "#three");

    click_at(&mut world, AT_ONE);
    assert_eq!(
        modality(&world, canvas),
        crate::UiFocusModality::Pointer,
        "a press should record that a pointer seated focus"
    );

    world.resource_mut::<UiActionStream>().begin_frame();
    let landed = move_focus(&mut world, canvas, acacia_ui_api::UiFocusDirection::Next);
    assert_eq!(focused(&world, canvas), Some(three));
    assert_eq!(
        landed,
        Some(canvas_state_identity(&world, canvas, three)),
        "the move should report the element it reached by the identity the \
         instance handed out"
    );
    assert_eq!(
        modality(&world, canvas),
        crate::UiFocusModality::Programmatic,
        "a move nobody pressed a key for should say so"
    );
    assert_eq!(
        focus_kinds(&world),
        vec![(UiEventId::Focus, UiEventPhase::End), (UiEventId::Focus, UiEventPhase::Start)],
        "the move should be published as the pair it is"
    );
    assert_eq!(
        addressed(&world, (UiEventId::Focus, UiEventPhase::Start)),
        vec![(canvas, three)],
        "the focus should name the element the command reached"
    );
    assert_eq!(
        addressed(&world, (UiEventId::Focus, UiEventPhase::End)),
        vec![(canvas, one)],
        "the blur should name the element the command left"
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

/// The identity `canvas` hands out for `node`.
fn canvas_state_identity(
    world: &World,
    canvas: acacia_core::Entity,
    node: u32,
) -> acacia_ui_api::UiElementId {
    world
        .resource::<UiDocumentStore>()
        .get(canvas)
        .expect("the canvas is mounted")
        .identify(node)
}

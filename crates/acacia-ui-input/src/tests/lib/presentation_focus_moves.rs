// Moving focus by name. A script asks for the move a key makes, so the two are
// answered from the one order: the pages here are the ones the keys are tested
// against, walked again through the presentation surface.

#[test]
fn a_named_direction_lands_where_the_arrow_key_lands() {
    use acacia_ui_api::UIFocusDirection::{Down, Left, Right, Up};

    let (mut typed, canvas) = navigation_world(GRID_PAGE);
    click_at(&mut typed, AT_B);
    let by_key: Vec<Option<Entity>> = ["ArrowLeft", "ArrowDown", "ArrowRight", "ArrowUp"]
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
    move_focus(&mut world, canvas, acacia_ui_api::UIFocusDirection::Left);
    assert_eq!(
        focused(&world, canvas),
        Some(a),
        "the walk should start at a"
    );

    move_focus(&mut world, canvas, acacia_ui_api::UIFocusDirection::Right);
    assert_eq!(
        focused(&world, canvas),
        Some(d),
        "a named direction should go where the author sent it rather than to the \
         element beside it"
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

    move_focus(&mut world, canvas, acacia_ui_api::UIFocusDirection::Right);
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
        acacia_ui_mount::UIFocusModality::Pointer,
        "a press should record that a pointer seated focus"
    );

    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    let landed = move_focus(&mut world, canvas, acacia_ui_api::UIFocusDirection::Next);
    assert_eq!(focused(&world, canvas), Some(three));
    assert_eq!(
        landed,
        Some(canvas_state_identity(&world, canvas, three)),
        "the move should report the element it reached by the identity the \
         instance handed out"
    );
    assert_eq!(
        modality(&world, canvas),
        acacia_ui_mount::UIFocusModality::Programmatic,
        "a move nobody pressed a key for should say so"
    );
    assert_eq!(
        focus_kinds(&world),
        vec![(UIEventId::Focus, UIEventPhase::End), (UIEventId::Focus, UIEventPhase::Start)],
        "the move should be published as the pair it is"
    );
    assert_eq!(
        addressed(&world, (UIEventId::Focus, UIEventPhase::Start)),
        vec![(canvas, three)],
        "the focus should name the element the command reached"
    );
    assert_eq!(
        addressed(&world, (UIEventId::Focus, UIEventPhase::End)),
        vec![(canvas, one)],
        "the blur should name the element the command left"
    );
}

/// The identity `canvas` hands out for `node`.
fn canvas_state_identity(
    world: &World,
    canvas: acacia_core::Entity,
    node: Entity,
) -> acacia_ui_api::UIElementId {
    world
        .resource::<UIDocumentStore>()
        .get(canvas)
        .expect("the canvas is mounted")
        .identify(node)
}

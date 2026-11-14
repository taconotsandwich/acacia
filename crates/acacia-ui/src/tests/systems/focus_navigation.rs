// Where focus goes when nobody touches it. Tab walks the order the elements
// were written in, with `tab-index` naming a place ahead of it and a negative
// index taking an element out of the walk without taking away its ability to
// hold focus at all. The arrows walk the laid-out order instead -- the nearest
// element that way -- unless the author named where a direction goes, which
// replaces the geometry rather than hinting at it.

/// Four boxes across the canvas, written `one`, `skipped`, `three`,
/// `promoted`. `skipped` names a negative place, so a pointer reaches it and
/// tabbing never does; `promoted` names a positive one, so it comes first
/// however late it was written.
const TAB_PAGE: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#one { width: 50px; height: 40px; }
#skipped { width: 50px; height: 40px; }
#three { width: 50px; height: 40px; }
#promoted { width: 50px; height: 40px; }
</style></head><body><div id="one" focusable></div><div id="skipped" tab-index="-1"></div><div id="three" focusable></div><div id="promoted" focusable tab-index="1"></div></body></html>"#;

/// Two boxes over two boxes, so every direction has somewhere to go from the
/// middle and nowhere to go from a corner. `a` sends right where the geometry
/// would not, `b` sends down at something that cannot hold focus, and `c` sends
/// up at its own row -- an element that exists and still holds nothing.
const GRID_PAGE: &str = r##"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; flex-direction: column; }
#top { width: 200px; height: 40px; display: flex; }
#bottom { width: 200px; height: 40px; display: flex; }
#a { width: 60px; height: 40px; }
#b { width: 60px; height: 40px; }
#c { width: 60px; height: 40px; }
#d { width: 60px; height: 40px; }
</style></head><body><div id="top"><div id="a" focusable navigation-right="#d"></div><div id="b" focusable navigation-down="#nowhere"></div></div><div id="bottom"><div id="c" focusable navigation-up="#top"></div><div id="d" focusable></div></div></body></html>"##;

/// A page with a dialog over it that is up from the start, so both walks are
/// the dialog's for as long as it stands.
const MODAL_TABS: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; flex-direction: column; }
#page { width: 200px; height: 30px; }
#dialog { width: 200px; height: 40px; display: flex; flex-direction: column; }
#cancel { width: 200px; height: 20px; }
#ok { width: 200px; height: 20px; }
</style></head><body><div id="page" focusable></div><div id="dialog" focus-scope="modal"><div id="cancel" focusable></div><div id="ok" focusable></div></div></body></html>"#;

/// A field, a slider and a plain box in a row: the first two answer the arrow
/// keys themselves, the third does not.
const SHARED_KEYS: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#field { width: 70px; height: 40px; }
#level { width: 70px; height: 40px; }
#after { width: 60px; height: 40px; }
</style></head><body><input id="field" type="text" value="ab"></input><slider id="level" min="0" max="10" value="5"></slider><div id="after" focusable></div></body></html>"#;

/// Where each element of the pages above is, and where the canvas holds nothing
/// -- the pointer parks there while the keys do the work, so nothing it hovers
/// can be mistaken for what the keys decided.
const AT_ONE: [f32; 2] = [25.0, 20.0];
const AT_SKIPPED: [f32; 2] = [75.0, 20.0];
const AT_THREE: [f32; 2] = [125.0, 20.0];
const AT_B: [f32; 2] = [90.0, 20.0];
const AT_TEXT_FIELD: [f32; 2] = [35.0, 20.0];
const AWAY_FROM_EVERYTHING: [f32; 2] = [190.0, 95.0];

/// A world holding one canvas of `html` on the primary window, with no focus on
/// it yet.
fn navigation_world(html: &str) -> (World, acacia_core::Entity) {
    let (world, canvas, _) = two_window_input_world(html, html);
    (world, canvas)
}

/// Route one frame holding exactly `keys`. The window reports the pointer it
/// must report for a frame to be routed at all, parked away from everything, so
/// the only thing this frame states is which keys are down.
fn hold_keys(world: &mut World, keys: &[&str]) {
    let frames = world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, AWAY_FROM_EVERYTHING, &[]);
    window_keys(world, PRIMARY_WINDOW_ID, keys);
    route_frame(world);
}

/// Press `key` with `held` down, then let `key` go. A key that never lifts
/// never goes down again, so the frame that releases it is what lets the next
/// tap be a tap.
fn tap_key(world: &mut World, held: &[&str], key: &str) {
    let mut down: Vec<&str> = held.to_vec();
    down.push(key);
    hold_keys(world, &down);
    hold_keys(world, held);
}

/// Tap Tab with nothing else down.
fn tab_key(world: &mut World) {
    tap_key(world, &[], "Tab");
}

/// The focus moves this frame published, in the order they went out.
fn focus_kinds(world: &World) -> Vec<(UiEventId, UiEventPhase)> {
    frame_kinds(world)
        .into_iter()
        .filter(|kind| matches!(kind, (UiEventId::Focus, UiEventPhase::End) | (UiEventId::Focus, UiEventPhase::Start)))
        .collect()
}

#[test]
fn tab_walks_the_order_the_elements_were_written_in() {
    let (mut world, canvas) = navigation_world(TAB_PAGE);
    let one = node_index(&world, canvas, "#one");
    let three = node_index(&world, canvas, "#three");
    let promoted = node_index(&world, canvas, "#promoted");

    click_at(&mut world, AT_ONE);
    assert_eq!(
        focused(&world, canvas),
        Some(one),
        "the press should have put focus where the walk starts"
    );

    tab_key(&mut world);
    assert_eq!(
        focused(&world, canvas),
        Some(three),
        "tab should move to the next element that was written"
    );

    tab_key(&mut world);
    assert_eq!(
        focused(&world, canvas),
        Some(promoted),
        "tab should reach the last of the walk"
    );

    tab_key(&mut world);
    assert_eq!(
        focused(&world, canvas),
        Some(one),
        "tab off the end should come back to the beginning"
    );
}

#[test]
fn shift_tab_walks_that_order_backwards() {
    let (mut world, canvas) = navigation_world(TAB_PAGE);
    let one = node_index(&world, canvas, "#one");
    let three = node_index(&world, canvas, "#three");
    let promoted = node_index(&world, canvas, "#promoted");

    click_at(&mut world, AT_THREE);
    tap_key(&mut world, &["ShiftLeft"], "Tab");
    assert_eq!(
        focused(&world, canvas),
        Some(one),
        "shift-tab should move to the element written before this one"
    );

    tap_key(&mut world, &["ShiftLeft"], "Tab");
    assert_eq!(
        focused(&world, canvas),
        Some(promoted),
        "shift-tab should keep walking backwards"
    );

    tap_key(&mut world, &["ShiftLeft"], "Tab");
    assert_eq!(
        focused(&world, canvas),
        Some(three),
        "shift-tab off the beginning should come back to the end"
    );
}

#[test]
fn an_element_naming_a_place_takes_it_ahead_of_the_written_order() {
    let (mut world, canvas) = navigation_world(TAB_PAGE);
    let promoted = node_index(&world, canvas, "#promoted");

    tab_key(&mut world);
    assert_eq!(
        focused(&world, canvas),
        Some(promoted),
        "the element naming a place should come before every element that named none, \
         however late it was written"
    );
}

#[test]
fn an_element_written_out_of_the_walk_is_still_something_a_press_reaches() {
    let (mut world, canvas) = navigation_world(TAB_PAGE);
    let skipped = node_index(&world, canvas, "#skipped");

    click_at(&mut world, AT_SKIPPED);
    assert_eq!(
        focused(&world, canvas),
        Some(skipped),
        "a negative place should take an element out of the walk without taking away \
         its ability to hold focus"
    );

    let mut walked = Vec::new();
    for _ in 0..4 {
        tab_key(&mut world);
        walked.push(focused(&world, canvas));
    }
    assert!(
        !walked.contains(&Some(skipped)),
        "tabbing should never land on an element written out of the walk, but walked {walked:?}"
    );
}

#[test]
fn an_arrow_reaches_the_nearest_element_that_way() {
    let (mut world, canvas) = navigation_world(GRID_PAGE);
    let a = node_index(&world, canvas, "#a");
    let b = node_index(&world, canvas, "#b");
    let c = node_index(&world, canvas, "#c");
    let d = node_index(&world, canvas, "#d");

    click_at(&mut world, AT_B);
    tap_key(&mut world, &[], "ArrowLeft");
    assert_eq!(
        focused(&world, canvas),
        Some(a),
        "left should reach the element beside this one rather than the one below it"
    );

    tap_key(&mut world, &[], "ArrowDown");
    assert_eq!(
        focused(&world, canvas),
        Some(c),
        "down should reach the element under this one rather than the one across from it"
    );

    tap_key(&mut world, &[], "ArrowRight");
    assert_eq!(
        focused(&world, canvas),
        Some(d),
        "right should cross the row"
    );

    tap_key(&mut world, &[], "ArrowUp");
    assert_eq!(
        focused(&world, canvas),
        Some(b),
        "up should come back the way down went"
    );
}

#[test]
fn an_arrow_with_nothing_that_way_moves_focus_nowhere() {
    let (mut world, canvas) = navigation_world(GRID_PAGE);
    let a = node_index(&world, canvas, "#a");

    click_at(&mut world, AT_B);
    tap_key(&mut world, &[], "ArrowLeft");

    tap_key(&mut world, &[], "ArrowUp");
    assert_eq!(
        focused(&world, canvas),
        Some(a),
        "up from the top row should leave focus where it is"
    );

    tap_key(&mut world, &[], "ArrowLeft");
    assert_eq!(
        focused(&world, canvas),
        Some(a),
        "left from the first column should leave focus where it is"
    );
}

#[test]
fn an_authored_direction_replaces_what_the_geometry_would_answer() {
    let (mut world, canvas) = navigation_world(GRID_PAGE);
    let a = node_index(&world, canvas, "#a");
    let d = node_index(&world, canvas, "#d");

    click_at(&mut world, AT_B);
    tap_key(&mut world, &[], "ArrowLeft");
    assert_eq!(
        focused(&world, canvas),
        Some(a),
        "the walk should start at a"
    );

    tap_key(&mut world, &[], "ArrowRight");
    assert_eq!(
        focused(&world, canvas),
        Some(d),
        "right should go where the author sent it rather than to the element beside it"
    );
}

#[test]
fn a_direction_naming_nothing_that_can_hold_focus_moves_focus_nowhere() {
    let (mut world, canvas) = navigation_world(GRID_PAGE);
    let a = node_index(&world, canvas, "#a");
    let b = node_index(&world, canvas, "#b");
    let c = node_index(&world, canvas, "#c");

    click_at(&mut world, AT_B);
    tap_key(&mut world, &[], "ArrowDown");
    assert_eq!(
        focused(&world, canvas),
        Some(b),
        "a direction naming an element the document does not have should move focus \
         nowhere rather than fall back to the geometry it was written to replace"
    );

    tap_key(&mut world, &[], "ArrowLeft");
    tap_key(&mut world, &[], "ArrowDown");
    assert_eq!(focused(&world, canvas), Some(c), "the walk should reach c");

    tap_key(&mut world, &[], "ArrowUp");
    assert_eq!(
        focused(&world, canvas),
        Some(c),
        "a direction naming something that cannot hold focus should move focus nowhere, \
         though the geometry would have answered a"
    );
    assert_ne!(
        focused(&world, canvas),
        Some(a),
        "the authored direction should have replaced the geometry, not deferred to it"
    );
}

#[test]
fn a_modal_scope_owns_both_walks() {
    let (mut world, canvas) = navigation_world(MODAL_TABS);
    let page = node_index(&world, canvas, "#page");
    let cancel = node_index(&world, canvas, "#cancel");
    let ok = node_index(&world, canvas, "#ok");

    // The frame the dialog is first routed on is the one it takes focus in.
    hold_keys(&mut world, &[]);
    assert_eq!(
        focused(&world, canvas),
        Some(cancel),
        "the scope should have taken focus to the element it starts on"
    );

    tab_key(&mut world);
    assert_eq!(
        focused(&world, canvas),
        Some(ok),
        "tab should walk the scope's own order"
    );

    tab_key(&mut world);
    assert_eq!(
        focused(&world, canvas),
        Some(cancel),
        "tab off the end of a scope should come back to its start rather than leave it"
    );
    assert_ne!(
        focused(&world, canvas),
        Some(page),
        "a walk bounded by a scope should never reach the page behind it"
    );

    tap_key(&mut world, &["ShiftLeft"], "Tab");
    assert_eq!(
        focused(&world, canvas),
        Some(ok),
        "shift-tab off the beginning of a scope should come back to its end"
    );
}

#[test]
fn the_arrows_belong_to_a_control_that_answers_them_and_tab_never_does() {
    let (mut world, canvas) = navigation_world(SHARED_KEYS);
    let field = node_index(&world, canvas, "#field");
    let level = node_index(&world, canvas, "#level");
    let after = node_index(&world, canvas, "#after");

    click_at(&mut world, AT_TEXT_FIELD);
    assert_eq!(
        focused(&world, canvas),
        Some(field),
        "the press should have focused the field"
    );

    tap_key(&mut world, &[], "ArrowRight");
    assert_eq!(
        focused(&world, canvas),
        Some(field),
        "an arrow in a field moves the caret, so focus should stay where it is"
    );

    tab_key(&mut world);
    assert_eq!(
        focused(&world, canvas),
        Some(level),
        "tab is nobody else's key, so it should leave the field"
    );

    tap_key(&mut world, &[], "ArrowRight");
    assert_eq!(
        focused(&world, canvas),
        Some(level),
        "an arrow on a slider steps it, so focus should stay where it is"
    );

    tab_key(&mut world);
    assert_eq!(
        focused(&world, canvas),
        Some(after),
        "tab should leave the slider too"
    );

    tap_key(&mut world, &[], "ArrowLeft");
    assert_eq!(
        focused(&world, canvas),
        Some(level),
        "an arrow on an element that answers nothing should move focus"
    );
}

#[test]
fn a_move_the_keys_made_says_so_and_is_published() {
    let (mut world, canvas) = navigation_world(TAB_PAGE);
    let one = node_index(&world, canvas, "#one");
    let three = node_index(&world, canvas, "#three");

    click_at(&mut world, AT_ONE);
    assert_eq!(
        modality(&world, canvas),
        crate::UiFocusModality::Pointer,
        "a press should record that a pointer seated focus"
    );

    hold_keys(&mut world, &["Tab"]);
    assert_eq!(
        focused(&world, canvas),
        Some(three),
        "the tab should have moved focus"
    );
    assert_eq!(
        modality(&world, canvas),
        crate::UiFocusModality::Keyboard,
        "a move the keys made should record that the keys made it"
    );
    assert_eq!(
        focus_kinds(&world),
        vec![(UiEventId::Focus, UiEventPhase::End), (UiEventId::Focus, UiEventPhase::Start)],
        "the move should be published as the pair it is"
    );
    assert_eq!(
        addressed(&world, (UiEventId::Focus, UiEventPhase::Start)),
        vec![(canvas, three)],
        "the focus should name the element the keys reached"
    );
    assert_eq!(
        addressed(&world, (UiEventId::Focus, UiEventPhase::End)),
        vec![(canvas, one)],
        "the blur should name the element the keys left"
    );
}

#[test]
fn tab_into_a_field_selects_its_whole_text() {
    let (mut world, entity) = navigation_world(SHARED_KEYS);
    let field = node_index(&world, entity, "#field");
    let level = node_index(&world, entity, "#level");

    click_at(&mut world, AT_TEXT_FIELD);
    tab_key(&mut world);
    assert_eq!(focused(&world, entity), Some(level));

    tap_key(&mut world, &["ShiftLeft"], "Tab");
    assert_eq!(focused(&world, entity), Some(field));
    assert_eq!(
        canvas(&world, entity).selection().range(),
        0.."ab".len(),
        "a field reached by Tab should have its whole text selected"
    );
}

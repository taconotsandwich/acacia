// Who holds the keys. Focus is one element per window rather than one per
// canvas, what may hold it is authored, and a scope written `modal` keeps it
// inside itself until it goes away -- handing it back where it took it from.

/// A page with something focusable on it and a dialog under it, so a test can
/// open the dialog and watch where focus goes. Everything fits the canvas, so
/// nothing shifts when the dialog appears, and the canvas below it all is bare
/// body -- a place to press that focuses nothing.
const DIALOG_PAGE: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; flex-direction: column; }
#page { width: 200px; height: 30px; }
#dialog { width: 200px; height: 40px; display: flex; flex-direction: column; }
#cancel { width: 200px; height: 20px; }
#ok { width: 200px; height: 20px; }
</style></head><body><div id="page" focusable></div><div id="dialog" focus-scope="modal"><div id="cancel" focusable></div><div id="ok" focusable default-focus></div></div></body></html>"#;

/// The same page with a second dialog inside the first, so a test can watch
/// focus come back one layer at a time.
const NESTED_DIALOGS: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; flex-direction: column; }
#page { width: 200px; height: 30px; }
#outer { width: 200px; height: 60px; display: flex; flex-direction: column; }
#confirm { width: 200px; height: 30px; }
#inner { width: 200px; height: 30px; }
#really { width: 200px; height: 30px; }
</style></head><body><div id="page" focusable></div><div id="outer" focus-scope="modal"><div id="confirm" focusable default-focus></div><div id="inner" focus-scope="modal"><div id="really" focusable></div></div></div></body></html>"#;

/// The same page with a text field on it and one in the dialog, so a test can
/// select text and watch what each field keeps as the dialog comes and goes.
const FIELD_DIALOG_PAGE: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; flex-direction: column; }
#name { width: 200px; height: 30px; }
#dialog { width: 200px; height: 40px; display: flex; flex-direction: column; }
#rename { width: 200px; height: 20px; }
#ok { width: 200px; height: 20px; }
</style></head><body><input id="name" value="hello"><div id="dialog" focus-scope="modal"><input id="rename" value="world" default-focus><div id="ok" focusable></div></div></body></html>"#;

/// Where the page sits, where the dialog's first button sits once the dialog is
/// up, and a point below everything authored -- bare body, which states nothing
/// and so takes no focus.
const ON_PAGE: [f32; 2] = [20.0, 15.0];
const ON_CANCEL: [f32; 2] = [20.0, 40.0];
const BELOW_EVERYTHING: [f32; 2] = [20.0, 85.0];

/// A world holding one canvas of `html`, with `hidden` mounted but not shown --
/// the way an author keeps a dialog written and closed.
fn focus_world(html: &str, hidden: &str) -> (World, acacia_core::Entity) {
    let (mut world, canvas, _) = two_window_input_world(html, html);
    let node = node_index(&world, canvas, hidden);
    show(&mut world, canvas, node, false);
    (world, canvas)
}

/// Show or hide one element, settle the canvas so layout and hit-testing have
/// caught up, and route the frame that follows. The window starts a frame of
/// its own so a press an earlier frame reported is not delivered twice.
fn show(world: &mut World, canvas: acacia_core::Entity, node: u32, visible: bool) {
    world
        .resource_mut::<UiDocumentStore>()
        .get_mut(canvas)
        .expect("the canvas should still be mounted")
        .set_visible_at(node, visible);
    settle_documents(world);
    world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .begin_frame();
    route_frame(world);
}

/// Press the primary window's pointer at `position`, leaving it held so a test
/// reads the frame the press itself decided.
fn press_at(world: &mut World, position: [f32; 2]) {
    report_pointer(world, PRIMARY_WINDOW_ID, position, &["LeftButton"]);
}

/// Let go of the pointer where it is, so the frame after this one reports a
/// press rather than a pointer that never lifted.
fn release_at(world: &mut World, position: [f32; 2]) {
    report_pointer(world, PRIMARY_WINDOW_ID, position, &[]);
}

/// Press and let go at `position`, so nothing is left holding the pointer.
fn click_at(world: &mut World, position: [f32; 2]) {
    press_at(world, position);
    release_at(world, position);
}

/// The element `canvas` currently holds focus on.
fn focused(world: &World, canvas: acacia_core::Entity) -> Option<u32> {
    world
        .resource::<UiDocumentStore>()
        .get(canvas)
        .and_then(|state| state.focused_node)
}

/// Select from `anchor` to `caret` in `field`'s text, the way a drag across it
/// would.
fn select_text(world: &mut World, canvas: acacia_core::Entity, field: u32, anchor: usize, caret: usize) {
    let store = world.resource_mut::<UiDocumentStore>();
    let state = store
        .get_mut(canvas)
        .expect("the canvas should still be mounted");
    let value = state.direct_text_content(field).unwrap_or_default();
    for (offset, extend) in [(anchor, false), (caret, true)] {
        state.text_field_mut(field).apply(
            &value,
            acacia_ui_text::TextFieldPolicy::default(),
            acacia_ui_text::TextFieldOp::Place {
                offset,
                affinity: acacia_ui_text::TextAffinity::Downstream,
                extend,
            },
        );
    }
}

/// What the field focused on `canvas` has selected, and where its caret is.
fn focused_selection(world: &World, canvas: acacia_core::Entity) -> acacia_ui_text::TextSelection {
    world
        .resource::<UiDocumentStore>()
        .get(canvas)
        .expect("the canvas should still be mounted")
        .selection()
}

/// What moved focus to where it is on `canvas`.
fn modality(world: &World, canvas: acacia_core::Entity) -> crate::UiFocusModality {
    world
        .resource::<UiDocumentStore>()
        .get(canvas)
        .expect("the canvas should still be mounted")
        .focus_modality
}

#[test]
fn an_element_written_focusable_takes_focus_from_a_press() {
    let (mut world, canvas) = focus_world(DIALOG_PAGE, "#dialog");
    let page = node_index(&world, canvas, "#page");

    click_at(&mut world, ON_PAGE);
    assert_eq!(
        focused(&world, canvas),
        Some(page),
        "a press should focus the element written focusable"
    );

    click_at(&mut world, BELOW_EVERYTHING);
    assert_eq!(
        focused(&world, canvas),
        Some(page),
        "a press on something that takes no focus should leave it where it was"
    );
}

#[test]
fn a_modal_scope_takes_focus_to_the_element_it_starts_on() {
    let (mut world, canvas) = focus_world(DIALOG_PAGE, "#dialog");
    let dialog = node_index(&world, canvas, "#dialog");
    let ok = node_index(&world, canvas, "#ok");
    let cancel = node_index(&world, canvas, "#cancel");

    show(&mut world, canvas, dialog, true);

    assert_eq!(
        focused(&world, canvas),
        Some(ok),
        "the scope should start on the element that says it is the default, not on {cancel:?}"
    );
    assert_eq!(
        addressed(&world, (UiEventId::Focus, UiEventPhase::Start)),
        vec![(canvas, ok)],
        "the scope seating focus should be published like any other focus move"
    );
}

#[test]
fn a_press_outside_a_modal_scope_moves_focus_nowhere() {
    let (mut world, canvas) = focus_world(DIALOG_PAGE, "#dialog");
    let dialog = node_index(&world, canvas, "#dialog");
    let ok = node_index(&world, canvas, "#ok");
    let cancel = node_index(&world, canvas, "#cancel");
    show(&mut world, canvas, dialog, true);

    press_at(&mut world, ON_PAGE);
    assert_eq!(
        focused(&world, canvas),
        Some(ok),
        "a press outside the scope should not take focus out of it, nor blur it"
    );
    assert_eq!(
        addressed(&world, (UiEventId::Focus, UiEventPhase::End)),
        Vec::new(),
        "nothing lost focus, so nothing should have been told it did"
    );
    release_at(&mut world, ON_PAGE);

    click_at(&mut world, ON_CANCEL);
    assert_eq!(
        focused(&world, canvas),
        Some(cancel),
        "a press inside the scope should move focus the way any press does"
    );
}

#[test]
fn focus_goes_back_to_where_the_scope_took_it_from() {
    let (mut world, canvas) = focus_world(DIALOG_PAGE, "#dialog");
    let dialog = node_index(&world, canvas, "#dialog");
    let page = node_index(&world, canvas, "#page");
    let ok = node_index(&world, canvas, "#ok");

    click_at(&mut world, ON_PAGE);
    show(&mut world, canvas, dialog, true);
    assert_eq!(
        focused(&world, canvas),
        Some(ok),
        "the dialog should be holding focus before it goes away"
    );

    show(&mut world, canvas, dialog, false);

    assert_eq!(
        focused(&world, canvas),
        Some(page),
        "closing the dialog should hand focus back to what had it before it opened"
    );
}

#[test]
fn a_field_focus_is_handed_back_to_keeps_its_selection_and_caret() {
    let (mut world, canvas) = focus_world(FIELD_DIALOG_PAGE, "#dialog");
    let dialog = node_index(&world, canvas, "#dialog");
    let name = node_index(&world, canvas, "#name");
    let rename = node_index(&world, canvas, "#rename");

    click_at(&mut world, ON_PAGE);
    select_text(&mut world, canvas, name, 1, 4);
    show(&mut world, canvas, dialog, true);
    assert_eq!(
        focused(&world, canvas),
        Some(rename),
        "the dialog should be holding focus before it goes away"
    );

    show(&mut world, canvas, dialog, false);

    assert_eq!(
        focused(&world, canvas),
        Some(name),
        "closing the dialog should hand focus back to the field"
    );
    assert_eq!(
        focused_selection(&world, canvas),
        acacia_ui_text::TextSelection::new(1, 4, acacia_ui_text::TextAffinity::Downstream),
        "a field focus is handed back to should find its selection and caret where it left \
         them, as Slint's text input keeps them through a popup"
    );
}

#[test]
fn a_field_focused_anew_starts_with_nothing_selected() {
    let (mut world, canvas) = focus_world(FIELD_DIALOG_PAGE, "#dialog");
    let dialog = node_index(&world, canvas, "#dialog");
    let rename = node_index(&world, canvas, "#rename");

    show(&mut world, canvas, dialog, true);
    select_text(&mut world, canvas, rename, 0, 5);
    show(&mut world, canvas, dialog, false);
    show(&mut world, canvas, dialog, true);

    assert_eq!(
        focused(&world, canvas),
        Some(rename),
        "the dialog should start on its own field again"
    );
    assert_eq!(
        focused_selection(&world, canvas),
        acacia_ui_text::TextSelection::default(),
        "a dialog opened again focuses its field anew, and a field focused anew starts with \
         nothing selected"
    );
}

#[test]
fn a_scope_inside_a_scope_hands_focus_back_one_layer_at_a_time() {
    let (mut world, canvas) = focus_world(NESTED_DIALOGS, "#outer");
    let outer = node_index(&world, canvas, "#outer");
    let inner = node_index(&world, canvas, "#inner");
    let page = node_index(&world, canvas, "#page");
    let confirm = node_index(&world, canvas, "#confirm");
    let really = node_index(&world, canvas, "#really");
    show(&mut world, canvas, inner, false);

    click_at(&mut world, ON_PAGE);
    show(&mut world, canvas, outer, true);
    assert_eq!(
        focused(&world, canvas),
        Some(confirm),
        "the outer scope should start on the element it says to"
    );

    show(&mut world, canvas, inner, true);
    assert_eq!(
        focused(&world, canvas),
        Some(really),
        "the innermost scope should own the keys once it is up"
    );

    show(&mut world, canvas, inner, false);
    assert_eq!(
        focused(&world, canvas),
        Some(confirm),
        "closing the inner scope should hand focus back to the scope around it"
    );

    show(&mut world, canvas, outer, false);
    assert_eq!(
        focused(&world, canvas),
        Some(page),
        "closing the outer scope should hand focus back to the page"
    );
}

#[test]
fn a_dialog_that_is_only_hidden_traps_nothing() {
    let (mut world, canvas) = focus_world(DIALOG_PAGE, "#dialog");
    let page = node_index(&world, canvas, "#page");

    click_at(&mut world, ON_PAGE);

    assert_eq!(
        focused(&world, canvas),
        Some(page),
        "a scope an author left written but not shown is not up, so it holds nothing"
    );
}

/// Two canvases covering one window, both with their dialog written but not
/// shown, and the one behind already holding focus -- the way a canvas left
/// focused by an earlier frame or by an assistive client is.
fn stacked_with_focus_behind(
    dialog_on_top: bool,
) -> (World, acacia_core::Entity, acacia_core::Entity, u32) {
    let (mut world, on_top, underneath) = stacked_canvases(DIALOG_PAGE);
    for canvas in [underneath, on_top] {
        let dialog = node_index(&world, canvas, "#dialog");
        world
            .resource_mut::<UiDocumentStore>()
            .get_mut(canvas)
            .expect("the canvas should still be mounted")
            .set_visible_at(dialog, dialog_on_top && canvas == on_top);
    }
    settle_documents(&mut world);
    let under_page = node_index(&world, underneath, "#page");
    world
        .resource_mut::<UiDocumentStore>()
        .get_mut(underneath)
        .expect("the canvas should still be mounted")
        .focused_node = Some(under_page);
    (world, on_top, underneath, under_page)
}

#[test]
fn a_press_takes_the_window_focus_off_the_canvas_behind() {
    let (mut world, on_top, underneath, under_page) = stacked_with_focus_behind(false);
    let top_page = node_index(&world, on_top, "#page");

    press_at(&mut world, ON_PAGE);

    assert_eq!(
        focused(&world, on_top),
        Some(top_page),
        "the canvas the press landed on should be the one holding focus"
    );
    assert_eq!(
        focused(&world, underneath),
        None,
        "the window has one focus, so the canvas behind should have let go of it"
    );
    assert_eq!(
        addressed(&world, (UiEventId::Focus, UiEventPhase::End)),
        vec![(underneath, under_page)],
        "the canvas that let go should be told it did"
    );
}

#[test]
fn focus_a_pointer_seated_is_not_focus_a_scope_seated() {
    let (mut world, canvas) = focus_world(DIALOG_PAGE, "#dialog");
    let dialog = node_index(&world, canvas, "#dialog");

    click_at(&mut world, ON_PAGE);
    assert_eq!(
        modality(&world, canvas),
        crate::UiFocusModality::Pointer,
        "a press put focus there, so nothing was navigated to"
    );

    show(&mut world, canvas, dialog, true);

    assert_eq!(
        modality(&world, canvas),
        crate::UiFocusModality::Programmatic,
        "a scope seating its own focus is not a person navigating to it"
    );
}

#[test]
fn a_window_settles_its_one_focus_even_when_no_pointer_reported_anything() {
    let (mut world, on_top, underneath, under_page) = stacked_with_focus_behind(false);
    let top_dialog = node_index(&world, on_top, "#dialog");
    let top_ok = node_index(&world, on_top, "#ok");

    // A dialog opens on the canvas in front. Nobody pressed anything, and this
    // window has never reported a pointer at all.
    show(&mut world, on_top, top_dialog, true);

    assert_eq!(
        focused(&world, on_top),
        Some(top_ok),
        "the scope should have taken focus on the canvas it opened on"
    );
    assert_eq!(
        focused(&world, underneath),
        None,
        "the window has one focus, so the canvas behind should have let go of it"
    );
    assert_eq!(
        addressed(&world, (UiEventId::Focus, UiEventPhase::End)),
        vec![(underneath, under_page)],
        "the canvas that let go should be told it did"
    );
}

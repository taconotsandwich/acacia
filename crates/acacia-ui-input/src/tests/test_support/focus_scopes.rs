pub fn an_element_written_focusable_takes_focus_from_a_press() {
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
        None,
        "a primary press on empty body blurs focus"
    );
}

pub fn a_modal_scope_takes_focus_to_the_element_it_starts_on() {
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
        addressed(&world, (UIEventId::Focus, UIEventPhase::Start)),
        vec![(canvas, ok)],
        "the scope seating focus should be published like any other focus move"
    );
}
// Who holds the keys. Focus is one element per window rather than one per
// canvas, what may hold it is authored, and a scope written `modal` keeps it
// inside itself until it goes away -- handing it back where it took it from.

/// A page with something focusable on it and a dialog under it, so a test can
/// open the dialog and watch where focus goes. Everything fits the canvas, so
/// nothing shifts when the dialog appears, and the canvas below it all is bare
/// body -- a place to press that focuses nothing.
pub(crate) const DIALOG_PAGE: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; flex-direction: column; }
#page { width: 200px; height: 30px; }
#dialog { width: 200px; height: 40px; display: flex; flex-direction: column; }
#dialog[hidden] { display: none; }
#cancel { width: 200px; height: 20px; }
#ok { width: 200px; height: 20px; }
</style></head><body><div id="page" tabindex="0"></div><div id="dialog" acacia-focus-scope="modal"><div id="cancel" tabindex="0"></div><div id="ok" tabindex="0" autofocus></div></div></body></html>"#;

/// Where the page sits, where the dialog's first button sits once the dialog is
/// up, and a point below everything authored -- bare body, which states nothing
/// and so takes no focus.
pub(crate) const ON_PAGE: [f32; 2] = [20.0, 15.0];

pub(crate) const BELOW_EVERYTHING: [f32; 2] = [20.0, 85.0];

/// A world holding one canvas of `html`, with `hidden` mounted but not shown --
/// the way an author keeps a dialog written and closed.
pub(crate) fn focus_world(html: &str, hidden: &str) -> (World, acacia_core::Entity) {
    let (mut world, canvas, _) = two_window_input_world(html, html);
    let node = node_index(&world, canvas, hidden);
    show(&mut world, canvas, node, false);
    (world, canvas)
}

/// Show or hide one element, settle the canvas so layout and hit-testing have
/// caught up, and route the frame that follows. The window starts a frame of
/// its own so a press an earlier frame reported is not delivered twice.
pub(crate) fn show(world: &mut World, canvas: acacia_core::Entity, node: u32, visible: bool) {
    world
        .resource_mut::<UIDocumentStore>()
        .get_mut(canvas)
        .expect("the canvas should still be mounted")
        .live_node_mut(node)
        .expect("node should be live")
        .set_hidden(!visible);
    settle_documents(world);
    world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .begin_frame();
    route_frame(world);
}

/// Press and let go at `position`, so nothing is left holding the pointer.
pub(crate) fn click_at(world: &mut World, position: [f32; 2]) {
    press_at(world, position);
    release_at(world, position);
}

/// Press the primary window's pointer at `position`, leaving it held so a test
/// reads the frame the press itself decided.
pub(crate) fn press_at(world: &mut World, position: [f32; 2]) {
    report_pointer(world, PRIMARY_WINDOW_ID, position, &["LeftButton"]);
}

/// Let go of the pointer where it is, so the frame after this one reports a
/// press rather than a pointer that never lifted.
pub(crate) fn release_at(world: &mut World, position: [f32; 2]) {
    report_pointer(world, PRIMARY_WINDOW_ID, position, &[]);
}

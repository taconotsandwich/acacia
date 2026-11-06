use super::*;
use acacia_editor::{
    presentation::hierarchy::{reparent_mark, world_hierarchy_rows},
    state::ConsoleLevel,
};
use acacia_ui_api::UiElementId;

/// A fresh world with `count` root nodes and nothing selected.
fn nodes(thread: &SessionThread, count: usize) -> Vec<String> {
    thread
        .handle()
        .with_session(move |session| {
            assert!(session.new_world(None).is_success());
            let ids = (0..count)
                .map(|_| {
                    session.clear_selection();
                    assert!(session.create_node().is_success());
                    session.snapshot().selected_node_id
                })
                .collect::<Vec<_>>();
            session.clear_selection();
            ids
        })
        .unwrap()
}

fn name(thread: &SessionThread, id: &str) -> String {
    thread
        .handle()
        .read()
        .snapshot
        .nodes
        .iter()
        .find(|node| node.id == id)
        .unwrap()
        .name
        .clone()
}

fn parent(thread: &SessionThread, id: &str) -> Option<String> {
    thread
        .handle()
        .read()
        .snapshot
        .nodes
        .iter()
        .find(|node| node.id == id)
        .unwrap()
        .parent_id
        .clone()
}

fn selected(thread: &SessionThread) -> Vec<String> {
    let mut ids = thread.handle().read().snapshot.selected_node_ids.clone();
    ids.sort();
    ids
}

fn sorted(ids: &[&String]) -> Vec<String> {
    let mut ids = ids.iter().map(|id| (*id).clone()).collect::<Vec<_>>();
    ids.sort();
    ids
}

fn last_log(thread: &SessionThread) -> (ConsoleLevel, String, String) {
    let entry = thread
        .handle()
        .read()
        .snapshot
        .console_entries
        .last()
        .cloned()
        .unwrap();
    (entry.level, entry.message, entry.source)
}

fn item(app: &App, entity: acacia_core::Entity, key: &str, local: &str) -> UiElementId {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    document
        .collection_item_handle(
            document.element_handle("hierarchy").unwrap(),
            &acacia_ui::UiSelectionKey::Text(key.into()),
            local,
        )
        .unwrap()
}

fn named(app: &App, entity: acacia_core::Entity, id: &str) -> UiElementId {
    let store = app.world.resource::<UiDocumentStore>();
    store.get(entity).unwrap().element_handle(id).unwrap()
}

fn rect(app: &App, entity: acacia_core::Entity, element: UiElementId) -> [f32; 4] {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let rect = acacia_ui::presentation_element_rect(&app.world, document, element).unwrap();
    [rect.x, rect.y, rect.width.get(), rect.height.get()]
}

fn middle(rect: [f32; 4]) -> [f32; 2] {
    [rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0]
}

fn row(app: &App, entity: acacia_core::Entity, key: &str) -> [f32; 4] {
    rect(app, entity, item(app, entity, key, "hierarchy-row"))
}

fn fill(app: &App, entity: acacia_core::Entity, element: UiElementId) -> [f32; 4] {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let color = document
        .style(document.resolve(element).unwrap())
        .background_color;
    [color.r, color.g, color.b, color.a]
}

fn assert_fill(app: &App, entity: acacia_core::Entity, element: UiElementId, gray: u8) {
    let expected = f32::from(gray) / 255.0;
    let actual = fill(app, entity, element);
    assert!(
        actual
            .iter()
            .zip([expected, expected, expected, 1.0])
            .all(|(channel, expected)| (channel - expected).abs() < 0.002),
        "expected #{gray:02x}{gray:02x}{gray:02x}, got {actual:?}"
    );
}

fn visible(app: &App, entity: acacia_core::Entity, element: UiElementId) -> bool {
    let store = app.world.resource::<UiDocumentStore>();
    acacia_ui::presentation_visible(store.get(entity).unwrap(), element).unwrap()
}

fn text(app: &App, entity: acacia_core::Entity, element: UiElementId) -> String {
    let store = app.world.resource::<UiDocumentStore>();
    acacia_ui::presentation_text(store.get(entity).unwrap(), element).unwrap()
}

fn focused(app: &App) -> Option<UiElementId> {
    app.world
        .resource::<acacia_ui::script::UiPresentationSnapshot>()
        .documents()[0]
        .focused
        .get()
}

/// A primary click whose modifier goes down only after the press, so only a
/// release that reads its own modifiers sees it.
fn click_with(app: &mut App, point: [f32; 2], modifier: Option<&str>) {
    pointer_frame(app, point, true);
    if let Some(key) = modifier {
        viewport::keys(app, &[(key, true)]);
    }
    pointer_frame(app, point, false);
    if let Some(key) = modifier {
        viewport::keys(app, &[(key, false)]);
    }
    app.world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .begin_frame();
    run_until_idle(app);
}

fn release(app: &mut App, point: [f32; 2]) {
    pointer_frame(app, point, false);
    app.world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .begin_frame();
    run_until_idle(app);
}

pub(super) fn type_text(app: &mut App, text: &str) {
    let frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.ingest(&acacia_window::WindowEvent {
        id: PRIMARY_WINDOW_ID,
        kind: acacia_window::WindowEventKind::Text(acacia_window::WindowTextEvent::Committed(
            text.into(),
        )),
    });
    app.update();
    app.world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .begin_frame();
    run_until_idle(app);
}

/// Slint's row selects on release: a press alone changes nothing, the primary
/// modifier held at the release adds the row, and Shift held at the release replaces
/// the selection with the range from the last clicked row.
#[test]
fn a_row_click_selects_on_release_with_the_modifiers_held_at_release() {
    let (mut app, thread, entity) = fixture();
    let ids = nodes(&thread, 3);
    let (a, b, c) = (&ids[0], &ids[1], &ids[2]);
    run_until_idle(&mut app);

    let point = middle(row(&app, entity, a));
    pointer_frame(&mut app, point, true);
    run_until_idle(&mut app);
    assert!(selected(&thread).is_empty(), "a press selects nothing");
    release(&mut app, point);
    assert_eq!(selected(&thread), vec![a.clone()]);
    let label = format!("Select node {}", name(&thread, a));
    assert_eq!(thread.handle().read().snapshot.undo_label, label);
    assert_eq!(
        last_log(&thread),
        (ConsoleLevel::Info, label, "command".to_owned())
    );

    let point = middle(row(&app, entity, c));
    click_with(&mut app, point, Some(PRIMARY_MODIFIER));
    assert_eq!(selected(&thread), sorted(&[a, c]));
    let point = middle(row(&app, entity, a));
    click_with(&mut app, point, Some("ShiftLeft"));
    assert_eq!(selected(&thread), sorted(&[a, b, c]));
    assert_eq!(&thread.handle().read().snapshot.selected_node_id, a);
    for id in [a, b, c] {
        assert_fill(&app, entity, item(&app, entity, id, "hierarchy-row"), 0x2b);
    }
    assert!(
        text(&app, entity, named(&app, entity, "status-context")).ends_with("3 selected nodes")
    );

    let point = middle(row(&app, entity, b));
    click_with(&mut app, point, None);
    assert_eq!(selected(&thread), vec![b.clone()]);
    let point = middle(row(&app, entity, c));
    click_with(&mut app, point, Some("ShiftLeft"));
    assert_eq!(selected(&thread), sorted(&[b, c]));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Slint's shortcut scope clears the selection on Escape while no text field
/// has focus, which logs the command; a focused field keeps its Escape.
#[test]
fn escape_clears_the_selection_unless_a_field_has_focus() {
    let (mut app, thread, entity) = fixture();
    let ids = nodes(&thread, 2);
    let a = ids[0].clone();
    let select = |thread: &SessionThread| {
        let a = a.clone();
        thread
            .handle()
            .command(move |session| session.select_node(&a))
            .unwrap();
    };
    select(&thread);
    run_until_idle(&mut app);
    viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]);
    assert!(selected(&thread).is_empty());
    assert_eq!(
        last_log(&thread),
        (
            ConsoleLevel::Info,
            "Clear selection".to_owned(),
            "command".to_owned()
        )
    );

    // Selected before the filter takes focus: a selection that changes the
    // inspector's target parks a focused field, as Slint does
    // (`inspector/park.rs`).
    select(&thread);
    run_until_idle(&mut app);
    let filter = named(&app, entity, "hierarchy-filter");
    let point = middle(rect(&app, entity, filter));
    click_at(&mut app, point);
    assert_eq!(focused(&app), Some(filter));
    viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]);
    assert_eq!(selected(&thread), vec![a.clone()]);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// The filter is the first stop of the tab chain and the World View the
/// second, so one Tab after a row click lands in the filter and the next in
/// the view.
#[test]
fn tab_after_a_row_click_focuses_the_filter() {
    let (mut app, thread, entity) = fixture();
    let ids = nodes(&thread, 2);
    run_until_idle(&mut app);
    let point = middle(row(&app, entity, &ids[0]));
    click_at(&mut app, point);
    assert_eq!(selected(&thread), vec![ids[0].clone()]);
    viewport::keys(&mut app, &[("Tab", true), ("Tab", false)]);
    assert_eq!(focused(&app), Some(named(&app, entity, "hierarchy-filter")));
    viewport::keys(&mut app, &[("Tab", true), ("Tab", false)]);
    assert_eq!(focused(&app), Some(named(&app, entity, "world-input")));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// The panel stacks Slint's scope header, filter strip and rows: 20px header,
/// 26px strip with a 22px field, and 20px rows with a 12px icon before the
/// label. Icons start at 26px and indent 12px per level; panel titles are bold.
#[test]
fn hierarchy_panel_lays_out_like_the_slint_panel() {
    let (mut app, thread, entity) = fixture();
    let (parent, child) = thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            assert!(session.create_node().is_success());
            let parent = session.snapshot().selected_node_id;
            assert!(session.create_node().is_success());
            (parent, session.snapshot().selected_node_id)
        })
        .unwrap();
    run_until_idle(&mut app);
    let first = world_hierarchy_rows(&thread.handle().read().snapshot)[0]
        .id
        .clone();
    let panel = named(&app, entity, "hierarchy-panel");
    let [panel_x, panel_y, _, _] = rect(&app, entity, panel);
    assert_fill(&app, entity, panel, 0x0a);
    let parent_label = item(&app, entity, &parent, "hierarchy-label");
    let child_label = item(&app, entity, &child, "hierarchy-label");
    let icon = item(&app, entity, &parent, "hierarchy-icon");
    let [icon_x, _, icon_width, icon_height] = rect(&app, entity, icon);
    assert_eq!(
        [icon_x - panel_x, icon_width, icon_height],
        [26.0, 12.0, 12.0]
    );
    assert_eq!(
        rect(&app, entity, parent_label)[0],
        icon_x + icon_width + 4.0
    );
    assert_eq!(
        rect(&app, entity, child_label)[0] - rect(&app, entity, parent_label)[0],
        12.0
    );
    assert_eq!(row(&app, entity, &parent)[3], 20.0);
    assert_eq!(row(&app, entity, &first)[1] - panel_y, 46.0);
    assert_eq!(
        rect(&app, entity, named(&app, entity, "hierarchy-filter"))[3],
        22.0
    );
    assert!(visible(
        &app,
        entity,
        item(&app, entity, &parent, "hierarchy-disclosure")
    ));
    assert!(!visible(
        &app,
        entity,
        item(&app, entity, &child, "hierarchy-disclosure")
    ));
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let style = |selector: &str| {
        let node = document.dom().query_selector(selector).unwrap();
        let style = document.style(node);
        (style.font_size, style.font_weight)
    };
    assert_eq!(
        document
            .style(document.resolve(parent_label).unwrap())
            .font_size,
        12.0
    );
    assert_eq!(style(".hierarchy-scope > label"), (12.0, 700));
    for (selector, weight) in [
        (".new-project-dialog > .panel-title", 700),
        ("#structure-panel > .panel-scope > label", 700),
    ] {
        assert_eq!(style(selector).1, weight, "{selector}");
    }
    let scope = document.dom().query_selector(".hierarchy-scope").unwrap();
    let scope = acacia_ui::UiActionSource::new(document, scope).element;
    drop(store);
    assert_eq!(rect(&app, entity, scope)[3], 20.0);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// The reparent cue row exists only while a node is marked, and names it.
#[test]
fn the_cue_row_shows_only_while_a_node_is_marked() {
    let (mut app, thread, entity) = fixture();
    let ids = nodes(&thread, 2);
    let a = ids[0].clone();
    run_until_idle(&mut app);
    let cue = named(&app, entity, "hierarchy-cue");
    assert!(!visible(&app, entity, cue));
    thread
        .handle()
        .command(move |session| {
            session.select_node(&a);
            session.mark_reparent_source()
        })
        .unwrap();
    run_until_idle(&mut app);
    assert!(visible(&app, entity, cue));
    let (_, mark) = reparent_mark(&thread.handle().read().snapshot);
    assert_eq!(text(&app, entity, cue), mark);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A row drag fills the row it would drop into, draws a line for a drop
/// before or after a row, keeps the source row lit, and keeps tracking the
/// rows by height once the pointer leaves the panel.
#[test]
fn hierarchy_drag_marks_its_zone_and_keeps_tracking_outside_the_panel() {
    let (mut app, thread, entity) = fixture();
    let ids = nodes(&thread, 3);
    let (a, b) = (&ids[0], &ids[1]);
    run_until_idle(&mut app);
    let source = middle(row(&app, entity, a));
    let target = row(&app, entity, b);
    let x = source[0];
    let before = item(&app, entity, b, "hierarchy-drop-before");
    let after = item(&app, entity, b, "hierarchy-drop-after");
    let target_row = item(&app, entity, b, "hierarchy-row");

    pointer_frame(&mut app, source, true);
    pointer_frame(&mut app, [x, target[1] + target[3] / 2.0], true);
    run_until_idle(&mut app);
    assert_fill(&app, entity, target_row, 0xff);
    assert_fill(&app, entity, item(&app, entity, a, "hierarchy-row"), 0x18);
    assert!(!visible(&app, entity, before) && !visible(&app, entity, after));

    pointer_frame(&mut app, [x, target[1] + 2.0], true);
    run_until_idle(&mut app);
    assert!(visible(&app, entity, before) && !visible(&app, entity, after));
    assert_eq!(fill(&app, entity, target_row)[3], 0.0);

    pointer_frame(&mut app, [x, target[1] + target[3] - 2.0], true);
    run_until_idle(&mut app);
    assert!(!visible(&app, entity, before) && visible(&app, entity, after));

    let inspector = rect(&app, entity, named(&app, entity, "inspector-panel"));
    let outside = [
        inspector[0] + inspector[2] / 2.0,
        target[1] + target[3] / 2.0,
    ];
    pointer_frame(&mut app, outside, true);
    run_until_idle(&mut app);
    assert_fill(&app, entity, target_row, 0xff);
    // Slint's row gesture ignores keys, so Escape leaves the drag running.
    viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]);
    assert_fill(&app, entity, target_row, 0xff);
    release(&mut app, outside);
    assert_eq!(parent(&thread, a).as_deref(), Some(b.as_str()));
    // The move selects the node it carried, as the session does for Slint.
    assert_eq!(selected(&thread), vec![a.clone()]);
    thread.handle().command(|session| session.undo()).unwrap();
    assert_eq!(parent(&thread, a), None);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Dropping a row back onto itself is a silent no-op: nothing moves, nothing
/// enters the history, and no toast reports it.
#[test]
fn releasing_a_drag_on_its_own_row_changes_nothing() {
    let (mut app, thread, entity) = fixture();
    let ids = nodes(&thread, 2);
    run_until_idle(&mut app);
    let before = thread.handle().read().snapshot;
    let source = middle(row(&app, entity, &ids[0]));
    let end = [source[0], source[1] + 6.0];
    pointer_frame(&mut app, source, true);
    pointer_frame(&mut app, end, true);
    release(&mut app, end);
    let after = thread.handle().read().snapshot;
    assert_eq!(after.nodes, before.nodes);
    assert_eq!(after.undo_label, before.undo_label);
    assert!(after.selected_node_ids.is_empty());
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    assert!(
        document
            .collection_item_handle(
                document.element_handle("notifications").unwrap(),
                &acacia_ui::UiSelectionKey::Text("0".into()),
                "notification",
            )
            .is_none()
    );
    drop(store);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// While the filter has text the rows still select on release, but a row
/// cannot be dragged.
/// Dropping a node onto its own child is refused without a word: nothing
/// moves and no toast reports it, as in Slint.
#[test]
fn dropping_a_node_onto_its_own_child_changes_nothing() {
    let (mut app, thread, entity) = fixture();
    let (outer, inner) = thread
        .handle()
        .with_session(|session| {
            assert!(session.new_world(None).is_success());
            assert!(session.create_node().is_success());
            let outer = session.snapshot().selected_node_id;
            assert!(session.create_node().is_success());
            let inner = session.snapshot().selected_node_id;
            session.clear_selection();
            (outer, inner)
        })
        .unwrap();
    run_until_idle(&mut app);
    assert_eq!(parent(&thread, &inner).as_deref(), Some(outer.as_str()));
    let source = middle(row(&app, entity, &outer));
    let target = middle(row(&app, entity, &inner));
    pointer_frame(&mut app, source, true);
    pointer_frame(&mut app, target, true);
    release(&mut app, target);
    assert_eq!(parent(&thread, &inner).as_deref(), Some(outer.as_str()));
    assert_eq!(parent(&thread, &outer), None);
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    assert!(
        document
            .collection_item_handle(
                document.element_handle("notifications").unwrap(),
                &acacia_ui::UiSelectionKey::Text("0".into()),
                "notification",
            )
            .is_none()
    );
    drop(store);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_filtered_hierarchy_selects_on_release_but_does_not_drag() {
    let (mut app, thread, entity) = fixture();
    let ids = nodes(&thread, 2);
    let (a, b) = (&ids[0], &ids[1]);
    run_until_idle(&mut app);
    let (first, second) = (name(&thread, a), name(&thread, b));
    let filter = first
        .chars()
        .zip(second.chars())
        .take_while(|(left, right)| left == right)
        .map(|(left, _)| left)
        .collect::<String>();
    assert!(!filter.is_empty(), "{first} / {second}");
    let field = {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let field = document.element_handle("hierarchy-filter").unwrap();
        acacia_ui::UiActionSource::new(document, document.resolve(field).unwrap())
    };
    type_field(&mut app, entity, &field, &filter);
    assert_eq!(
        world_hierarchy_rows(&thread.handle().read().snapshot).len(),
        2
    );
    let source = middle(row(&app, entity, a));
    let end = middle(row(&app, entity, b));
    pointer_frame(&mut app, source, true);
    pointer_frame(&mut app, end, true);
    run_until_idle(&mut app);
    assert!(fill(&app, entity, item(&app, entity, b, "hierarchy-row"))[0] < 0.5);
    release(&mut app, end);
    assert_eq!(parent(&thread, a), None);
    assert_eq!(selected(&thread), vec![a.clone()]);
    click_at(&mut app, end);
    assert_eq!(selected(&thread), vec![b.clone()]);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Edit > Rename opens the row's inline field with the caret at the start
/// and nothing selected, so typing inserts before the old name.
#[test]
fn edit_rename_opens_the_inline_field_with_the_caret_at_the_start() {
    let (mut app, thread, entity) = fixture();
    let ids = nodes(&thread, 1);
    let a = ids[0].clone();
    let selection = a.clone();
    thread
        .handle()
        .command(move |session| session.select_node(&selection))
        .unwrap();
    run_until_idle(&mut app);
    let old = name(&thread, &a);
    menus::open(&mut app, entity, "menu-edit");
    let rename = menus::point(&app, entity, "menu-edit", Some("rename"));
    click_at(&mut app, rename);
    let input = item(&app, entity, &a, "hierarchy-rename-input");
    assert_eq!(focused(&app), Some(input));
    {
        let store = app.world.resource::<UiDocumentStore>();
        let selection = store.get(entity).unwrap().selection();
        assert_eq!((selection.anchor(), selection.caret()), (0, 0));
    }
    type_text(&mut app, "Cam2");
    viewport::keys(&mut app, &[("Enter", true), ("Enter", false)]);
    assert_eq!(name(&thread, &a), format!("Cam2{old}"));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Slint's inline rename is a `FlatField` (`world_hierarchy.slint` 343-366):
/// Escape keeps the old name (`flat_field.slint` 115-125) and Enter renames,
/// and either takes the field down with the keyboard focus on it, so Edit >
/// Rename opens it again.
#[test]
fn escape_or_enter_in_an_inline_rename_takes_it_down_and_drops_focus() {
    let (mut app, thread, entity) = fixture();
    let ids = nodes(&thread, 1);
    let a = ids[0].clone();
    let selection = a.clone();
    thread
        .handle()
        .command(move |session| session.select_node(&selection))
        .unwrap();
    run_until_idle(&mut app);
    let old = name(&thread, &a);
    let open = |app: &mut App| {
        menus::open(app, entity, "menu-edit");
        let rename = menus::point(app, entity, "menu-edit", Some("rename"));
        click_at(app, rename);
        let input = item(app, entity, &a, "hierarchy-rename-input");
        assert_eq!(focused(app), Some(input));
        input
    };
    for (key, renamed) in [("Escape", old.clone()), ("Enter", format!("abc{old}"))] {
        let input = open(&mut app);
        assert_eq!(text(&app, entity, input), old, "{key}");
        type_text(&mut app, "abc");
        viewport::keys(&mut app, &[(key, true), (key, false)]);
        assert_eq!(name(&thread, &a), renamed, "{key}");
        assert!(!visible(&app, entity, input), "{key}");
        assert_eq!(focused(&app), None, "{key}");
        assert_eq!(selected(&thread), vec![a.clone()], "{key}");
    }
    let input = open(&mut app);
    assert_eq!(text(&app, entity, input), format!("abc{old}"));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

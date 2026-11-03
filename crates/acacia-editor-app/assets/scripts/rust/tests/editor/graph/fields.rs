//! A fixture domain's node edits a reference, a list of references and an ordered
//! list through the shared reference and list controls.

use super::*;

const NIL: &str = "00000000-0000-0000-0000-000000000000";
const ROW: &str = "property:22222222-2222-4222-8222-222222222222";

fn fixture() -> (
    tempfile::TempDir,
    App,
    SessionThread,
    acacia_core::Entity,
    std::path::PathBuf,
) {
    let properties = format!(
        "[nodes.properties.reference]\n\
         kind = \"asset\"\n\
         value = {{ asset = \"{NIL}\" }}\n\n\
         [nodes.properties.references]\n\
         kind = \"list\"\n\
         value = {{ element_type = \"acacia.test.reference\", values = [\
         {{ kind = \"asset\", value = {{ asset = \"{NIL}\" }} }}] }}\n\n\
         [nodes.properties.sequence]\n\
         kind = \"list\"\n\
         value = {{ element_type = \"acacia.graph.float\", values = [\
         {{ kind = \"f64\", value = 1.5 }}, \
         {{ kind = \"f64\", value = 2.5 }}, \
         {{ kind = \"f64\", value = 3.5 }}] }}\n\n\
         [nodes.properties.factor]"
    );
    let authored = std::str::from_utf8(RICH)
        .unwrap()
        .replace("[nodes.properties.factor]", &properties);
    let (temp, mut app, thread, entity, source) = project_fixture_source(authored.as_bytes());
    // At the default pan the node's last rows fall under the panel's footer.
    thread
        .handle()
        .with_session(|session| session.set_graph_viewport([-200.0, -300.0], 1.0))
        .unwrap();
    run_until_idle(&mut app);
    (temp, app, thread, entity, source)
}

fn asset_id(thread: &SessionThread) -> String {
    thread.handle().read().snapshot.selected_asset_id.clone()
}

fn center(app: &App, entity: acacia_core::Entity, element: acacia_ui_api::UiElementId) -> [f32; 2] {
    let bounds = rect(app, entity, element);
    [bounds[0] + bounds[2] / 2.0, bounds[1] + bounds[3] / 2.0]
}

fn control(app: &App, entity: acacia_core::Entity, row: &str, id: &str) -> [f32; 2] {
    center(
        app,
        entity,
        item(app, entity, "graph-items", &format!("{ROW}:{row}"), id),
    )
}

fn is_open(app: &App, entity: acacia_core::Entity) -> bool {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    document.view().is_open_popup(
        document
            .resolve(document.element_handle("field-picker-popup").unwrap())
            .unwrap(),
    )
}

fn open_picker(app: &mut App, entity: acacia_core::Entity, row: &str) {
    let point = control(app, entity, row, "graph-property-asset");
    click_at(app, point);
    assert!(is_open(app, entity), "picker did not open on {row:?}");
    let source = {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        acacia_ui::UiActionSource::new(
            document,
            document
                .resolve(document.element_handle("picker-filter").unwrap())
                .unwrap(),
        )
    };
    type_field(app, entity, &source, "example");
}

fn option(app: &App, entity: acacia_core::Entity, value: &str) -> [f32; 2] {
    center(
        app,
        entity,
        item(
            app,
            entity,
            "field-options",
            &format!("value\n{value}"),
            "field-option",
        ),
    )
}

fn reference_label(app: &App, entity: acacia_core::Entity, row: &str) -> String {
    let element = item(
        app,
        entity,
        "graph-items",
        &format!("{ROW}:{row}"),
        "graph-property-reference",
    );
    let store = app.world.resource::<UiDocumentStore>();
    acacia_ui::presentation_text(store.get(entity).unwrap(), element).unwrap()
}

/// The element values the list rows show, in row order.
fn shown_sequence(app: &App, entity: acacia_core::Entity) -> Vec<String> {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let view = document.element_handle("graph-items").unwrap();
    (0..)
        .map_while(|index| {
            document.collection_item_handle(
                view,
                &acacia_ui::UiSelectionKey::Text(format!("{ROW}:sequence\n{index}")),
                "graph-property-value",
            )
        })
        .map(|element| acacia_ui::presentation_text(document, element).unwrap())
        .collect()
}

fn undo(thread: &SessionThread) {
    thread.handle().command(|session| session.undo()).unwrap();
}

fn external_edit(thread: &SessionThread) {
    thread
        .handle()
        .command(|session| {
            session
                .set_graph_node_property_by_text(SOURCE, "factor", "0.2")
                .0
        })
        .unwrap();
}

#[test]
fn a_reference_field_picks_and_clears_through_the_shared_popup_one_undo_each() {
    let (_temp, mut app, thread, entity, source) = fixture();
    let before = std::fs::read(&source).unwrap();
    let asset = asset_id(&thread);
    assert_eq!(reference_label(&app, entity, "reference"), "None");

    open_picker(&mut app, entity, "reference");
    let point = option(&app, entity, &asset);
    click_at(&mut app, point);
    assert!(!is_open(&app, entity));
    let picked = std::fs::read_to_string(&source).unwrap();
    assert!(picked.contains(&asset), "{picked}");
    let label = reference_label(&app, entity, "reference");
    assert!(label.contains("example"), "{label}");

    undo(&thread);
    run_until_idle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    assert_eq!(reference_label(&app, entity, "reference"), "None");

    open_picker(&mut app, entity, "reference");
    let point = option(&app, entity, &asset);
    click_at(&mut app, point);
    let picked = std::fs::read(&source).unwrap();
    open_picker(&mut app, entity, "reference");
    let point = option(&app, entity, "");
    click_at(&mut app, point);
    assert!(!is_open(&app, entity));
    let cleared = std::fs::read_to_string(&source).unwrap();
    assert!(!cleared.contains(&asset), "{cleared}");
    assert_eq!(reference_label(&app, entity, "reference"), "None");

    undo(&thread);
    assert_eq!(std::fs::read(&source).unwrap(), picked);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_list_of_references_picks_each_element_through_the_shared_popup() {
    let (_temp, mut app, thread, entity, source) = fixture();
    let before = std::fs::read(&source).unwrap();
    let asset = asset_id(&thread);

    open_picker(&mut app, entity, "references\n0");
    let point = option(&app, entity, &asset);
    click_at(&mut app, point);
    assert!(!is_open(&app, entity));
    let picked = std::fs::read_to_string(&source).unwrap();
    assert!(picked.contains(&asset), "{picked}");
    let label = reference_label(&app, entity, "references\n0");
    assert!(label.contains("example"), "{label}");
    assert_eq!(reference_label(&app, entity, "reference"), "None");

    undo(&thread);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn list_buttons_reorder_add_and_remove_with_one_undo_each() {
    let (_temp, mut app, thread, entity, source) = fixture();
    let before = std::fs::read(&source).unwrap();
    assert_eq!(shown_sequence(&app, entity), ["1.5", "2.5", "3.5"]);

    let edits: [(&str, &str, &[&str]); 4] = [
        ("sequence\n2", "graph-list-up", &["1.5", "3.5", "2.5"]),
        ("sequence\n0", "graph-list-down", &["2.5", "1.5", "3.5"]),
        ("sequence\n1", "graph-list-remove", &["1.5", "3.5"]),
        ("sequence", "graph-list-add", &["1.5", "2.5", "3.5", "3.5"]),
    ];
    for (row, button, expected) in edits {
        let point = control(&app, entity, row, button);
        click_at(&mut app, point);
        assert_eq!(shown_sequence(&app, entity), expected, "{button}");
        assert_ne!(std::fs::read(&source).unwrap(), before, "{button}");

        undo(&thread);
        run_until_idle(&mut app);
        assert_eq!(std::fs::read(&source).unwrap(), before, "{button}");
        assert_eq!(shown_sequence(&app, entity), ["1.5", "2.5", "3.5"]);
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_list_element_commits_from_its_row_control_with_one_undo() {
    let (_temp, mut app, thread, entity, source) = fixture();
    let before = std::fs::read(&source).unwrap();
    let point = control(&app, entity, "sequence\n1", "graph-property-value");
    editing::type_at(&mut app, point, "9.5");
    viewport::keys(&mut app, &[("Enter", true), ("Enter", false)]);
    run_until_idle(&mut app);
    assert_eq!(shown_sequence(&app, entity), ["1.5", "9.5", "3.5"]);

    undo(&thread);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    // A field shows what was typed until it gives up focus.
    focus_canvas(&mut app, entity);
    run_until_idle(&mut app);
    assert_eq!(shown_sequence(&app, entity), ["1.5", "2.5", "3.5"]);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn list_buttons_past_either_end_change_nothing() {
    let (_temp, mut app, thread, entity, source) = fixture();
    let before = std::fs::read(&source).unwrap();
    for (row, button) in [
        ("sequence\n0", "graph-list-up"),
        ("sequence\n2", "graph-list-down"),
    ] {
        let point = control(&app, entity, row, button);
        click_at(&mut app, point);
        assert_eq!(std::fs::read(&source).unwrap(), before, "{button}");
    }
    assert_eq!(shown_sequence(&app, entity), ["1.5", "2.5", "3.5"]);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_list_edit_against_a_stale_revision_is_rejected() {
    let (_temp, mut app, thread, entity, source) = fixture();
    let point = control(&app, entity, "sequence\n2", "graph-list-up");
    // No frame runs between the press and the release, so the surface still
    // shows the revision the button was pressed against.
    pointer_frame(&mut app, point, true);
    external_edit(&thread);
    let external = std::fs::read(&source).unwrap();
    pointer_frame(&mut app, point, false);
    run_until_idle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), external);
    assert_eq!(shown_sequence(&app, entity), ["1.5", "2.5", "3.5"]);

    // The same click against the revision now shown lands.
    click_at(&mut app, point);
    assert_eq!(shown_sequence(&app, entity), ["1.5", "3.5", "2.5"]);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_reference_pick_against_a_stale_revision_is_rejected_and_closes_the_popup() {
    let (_temp, mut app, thread, entity, source) = fixture();
    let asset = asset_id(&thread);
    open_picker(&mut app, entity, "reference");
    let point = option(&app, entity, &asset);
    pointer_frame(&mut app, point, true);
    external_edit(&thread);
    let external = std::fs::read(&source).unwrap();
    pointer_frame(&mut app, point, false);
    run_until_idle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), external);
    assert_eq!(reference_label(&app, entity, "reference"), "None");
    assert!(!is_open(&app, entity));

    // An edit that lands while the popup stands open closes it the same way.
    open_picker(&mut app, entity, "reference");
    thread
        .handle()
        .command(|session| {
            session
                .set_graph_node_property_by_text(SOURCE, "factor", "0.3")
                .0
        })
        .unwrap();
    run_until_idle(&mut app);
    assert!(!is_open(&app, entity));

    // A pick against the revision now shown lands.
    open_picker(&mut app, entity, "reference");
    let point = option(&app, entity, &asset);
    click_at(&mut app, point);
    let picked = std::fs::read_to_string(&source).unwrap();
    assert!(picked.contains(&asset), "{picked}");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

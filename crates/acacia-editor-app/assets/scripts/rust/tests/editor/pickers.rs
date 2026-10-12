use super::*;
use acacia_editor::presentation::{
    asset_structure::AssetStructurePanel,
    inspector::{InspectorPanel, InspectorRow},
};

fn panel(thread: &SessionThread) -> InspectorPanel {
    let snapshot = thread.handle().read().snapshot;
    InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot))
}

fn attach(thread: &SessionThread, component: &'static str) {
    thread
        .handle()
        .with_session(move |session| {
            assert!(session.new_world(None).is_success());
            assert!(session.create_node().is_success());
            let node = session.snapshot().selected_node_id;
            let result = session.attach_component_to_node(&node, component);
            assert!(result.is_success(), "{result:?}");
        })
        .unwrap();
}

fn item(
    app: &App,
    entity: acacia_core::Entity,
    view: &str,
    key: &str,
    local: &str,
) -> acacia_ui_api::UiElementId {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    document
        .collection_item_handle(
            document.element_handle(view).unwrap(),
            &acacia_ui::UiSelectionKey::Text(key.into()),
            local,
        )
        .unwrap()
}

fn click_element(app: &mut App, entity: acacia_core::Entity, element: acacia_ui_api::UiElementId) {
    let point = {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let rect = acacia_ui::presentation_element_rect(&app.world, document, element).unwrap();
        [
            rect.x + rect.width.get() / 2.0,
            rect.y + rect.height.get() / 2.0,
        ]
    };
    click_at(app, point);
}

fn open_field(
    app: &mut App,
    thread: &SessionThread,
    entity: acacia_core::Entity,
    kind: &str,
) -> InspectorRow {
    let panel = panel(thread);
    let (index, field) = panel
        .rows
        .iter()
        .enumerate()
        .find(|(_, row)| row.editor_kind == kind)
        .unwrap();
    let view = app
        .world
        .resource::<UiDocumentStore>()
        .get(entity)
        .unwrap()
        .element_handle("inspector-fields")
        .unwrap();
    app.world
        .resource_mut::<acacia_ui::script::UiPresentationCommands>()
        .set_scroll_offset(view, [0.0, index as f32 * 26.0]);
    settle(app);
    let source = item(
        app,
        entity,
        "inspector-fields",
        &field.stamp,
        "field-picker",
    );
    click_element(app, entity, source);
    assert!(is_open(app, entity));
    field.clone()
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

fn choose(app: &mut App, entity: acacia_core::Entity, key: &str) {
    let element = item(app, entity, "field-options", key, "field-option");
    click_element(app, entity, element);
}

fn filter(app: &mut App, entity: acacia_core::Entity, value: &str) {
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
    type_field(app, entity, &source, value);
}

fn named(app: &App, entity: acacia_core::Entity, id: &str) -> acacia_ui_api::UiElementId {
    let store = app.world.resource::<UiDocumentStore>();
    store.get(entity).unwrap().element_handle(id).unwrap()
}

fn rect(app: &App, entity: acacia_core::Entity, element: acacia_ui_api::UiElementId) -> [f32; 4] {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let rect = acacia_ui::presentation_element_rect(&app.world, document, element).unwrap();
    [rect.x, rect.y, rect.width.get(), rect.height.get()]
}

fn focused(app: &App) -> Option<acacia_ui_api::UiElementId> {
    app.world
        .resource::<acacia_ui::script::UiPresentationSnapshot>()
        .documents()[0]
        .focused
        .get()
}

/// The field popup and the field it opened from.
fn popup_and_field(
    app: &App,
    entity: acacia_core::Entity,
    field: &InspectorRow,
) -> ([f32; 4], [f32; 4]) {
    let anchor = item(
        app,
        entity,
        "inspector-fields",
        &field.stamp,
        "field-picker",
    );
    (
        rect(app, entity, named(app, entity, "field-picker-popup")),
        rect(app, entity, anchor),
    )
}

#[test]
fn flags_picker_keeps_open_for_multiple_edits_and_escape_preserves_undo() {
    let (mut app, thread, entity) = fixture();
    attach(&thread, "RenderLayers");
    settle(&mut app);
    let before = thread.handle().read().snapshot.nodes.clone();
    let row = open_field(&mut app, &thread, entity, "flags");
    let mask = row.raw_value.parse::<u32>().unwrap();
    for bit in [0, 1, 0] {
        choose(&mut app, entity, &format!("bit\n{bit}"));
        assert!(is_open(&app, entity), "flags picker closed after bit {bit}");
    }
    let current = panel(&thread)
        .rows
        .into_iter()
        .find(|row| row.editor_kind == "flags")
        .unwrap();
    assert_eq!(current.raw_value.parse::<u32>().unwrap(), mask ^ 2);
    viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]);
    settle(&mut app);
    assert!(!is_open(&app, entity));
    for _ in 0..3 {
        thread.handle().command(|session| session.undo()).unwrap();
    }
    assert_eq!(thread.handle().read().snapshot.nodes, before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn asset_picker_folders_and_filter_assign_a_reference_without_selecting_the_asset() {
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    let asset = thread.handle().read().snapshot.selected_asset_id.clone();
    attach(&thread, "UICanvas");
    settle(&mut app);
    let before = thread.handle().read().snapshot;
    let field = open_field(&mut app, &thread, entity, "asset");
    let snapshot = thread.handle().read().snapshot;
    let options = acacia_editor::presentation::options::reference_options(
        &snapshot,
        "asset",
        &field.asset_type,
        "",
        &Default::default(),
    );
    let folder = options.iter().find(|option| option.is_folder).unwrap();
    choose(&mut app, entity, &format!("folder\n{}", folder.value));
    assert!(is_open(&app, entity));
    assert_eq!(thread.handle().read().snapshot.nodes, before.nodes);
    filter(&mut app, entity, "Panel");
    choose(&mut app, entity, &format!("value\n{asset}"));
    assert!(!is_open(&app, entity));
    let after = thread.handle().read().snapshot;
    assert_eq!(after.inspector_target_id, before.inspector_target_id);
    let current = panel(&thread)
        .rows
        .into_iter()
        .find(|row| row.component == field.component && row.field_key == field.field_key)
        .unwrap();
    assert_eq!(current.raw_value, asset);
    thread.handle().command(|session| session.undo()).unwrap();
    assert_eq!(thread.handle().read().snapshot.nodes, before.nodes);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn enum_picker_keyboard_navigation_commits_only_on_enter_and_clickaway_cancels() {
    let (mut app, thread, entity) = fixture();
    attach(&thread, "UICanvas");
    settle(&mut app);
    let before = thread.handle().read().snapshot.nodes.clone();
    let field = open_field(&mut app, &thread, entity, "enum");
    let values = if field.option_values.is_empty() {
        &field.variants
    } else {
        &field.option_values
    };
    assert!(values.len() > 1);
    let first = item(
        &app,
        entity,
        "field-options",
        &format!("value\n{}", values[0]),
        "field-option",
    );
    app.world
        .resource_mut::<acacia_ui::script::UiPresentationCommands>()
        .focus(first);
    settle(&mut app);
    viewport::keys(&mut app, &[("ArrowDown", true), ("ArrowDown", false)]);
    settle(&mut app);
    assert!(is_open(&app, entity));
    assert_eq!(thread.handle().read().snapshot.nodes, before);
    viewport::keys(&mut app, &[("Enter", true), ("Enter", false)]);
    settle(&mut app);
    assert!(!is_open(&app, entity));
    let current = panel(&thread)
        .rows
        .into_iter()
        .find(|row| row.component == field.component && row.field_key == field.field_key)
        .unwrap();
    assert_eq!(current.selected_index, 1);
    thread.handle().command(|session| session.undo()).unwrap();
    settle(&mut app);
    assert_eq!(thread.handle().read().snapshot.nodes, before);
    open_field(&mut app, &thread, entity, "enum");
    click_at(&mut app, [10.0, 90.0]);
    assert!(!is_open(&app, entity));
    assert_eq!(thread.handle().read().snapshot.nodes, before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn document_reload_discards_the_picker_and_restores_inspector_controls() {
    let (mut app, thread, entity) = fixture();
    attach(&thread, "RenderLayers");
    settle(&mut app);
    open_field(&mut app, &thread, entity, "flags");
    let before = thread.handle().read().snapshot.nodes.clone();
    let handle = app
        .world
        .get_component::<UICanvas>(entity)
        .unwrap()
        .document
        .clone();
    let markup =
        include_str!("../../../../ui/editor.html").replace("Drop panels here", "Drop panels there");
    assert!(handle.reload_with(load_document(&markup)));
    app.world
        .send_event(acacia_loader::AssetEvent::Reloaded { id: handle.id() });
    for _ in 0..8 {
        app.update();
    }
    assert!(!is_open(&app, entity));
    assert_eq!(thread.handle().read().snapshot.nodes, before);
    open_field(&mut app, &thread, entity, "flags");
    assert!(is_open(&app, entity));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Slint's reference popup opens 4px under its field, 320 by 400 at least,
/// with its search field focused and None listed first.
#[test]
fn reference_picker_opens_under_its_field_with_its_search_focused() {
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    attach(&thread, "UICanvas");
    settle(&mut app);
    let field = open_field(&mut app, &thread, entity, "asset");
    let (popup, anchor) = popup_and_field(&app, entity, &field);
    assert_eq!(popup[2], anchor[2].max(320.0));
    assert_eq!(popup[3], 400.0);
    assert!((popup[1] - (anchor[1] + anchor[3] + 4.0)).abs() < 0.5);
    assert_eq!(focused(&app), Some(named(&app, entity, "picker-filter")));
    let none = rect(
        &app,
        entity,
        item(&app, entity, "field-options", "value\n", "field-option"),
    );
    let list = rect(&app, entity, named(&app, entity, "field-options"));
    assert!((none[1] - list[1]).abs() < 0.5, "{none:?} {list:?}");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Slint's combo popup is as wide as its field, 120 at least, and as tall as
/// its 24px choices, with no search field.
#[test]
fn combo_picker_fits_its_choices_without_a_search_field() {
    let (mut app, thread, entity) = fixture();
    attach(&thread, "UICanvas");
    settle(&mut app);
    let field = open_field(&mut app, &thread, entity, "enum");
    let (popup, anchor) = popup_and_field(&app, entity, &field);
    assert_eq!(popup[2], anchor[2].max(120.0));
    assert_eq!(
        popup[3],
        (field.variants.len() as f32 * 24.0 + 2.0).min(260.0)
    );
    let filter = named(&app, entity, "picker-filter");
    let shown = {
        let store = app.world.resource::<UiDocumentStore>();
        acacia_ui::presentation_visible(store.get(entity).unwrap(), filter).unwrap()
    };
    assert!(!shown);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Slint's asset field shows its asset in the Assets panel from the open
/// button, without opening the picker.
#[test]
fn asset_field_open_button_shows_its_asset_without_opening_the_picker() {
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    let asset = thread.handle().read().snapshot.selected_asset_id.clone();
    attach(&thread, "UICanvas");
    settle(&mut app);
    let field = open_field(&mut app, &thread, entity, "asset");
    filter(&mut app, entity, "Panel");
    choose(&mut app, entity, &format!("value\n{asset}"));
    assert!(!is_open(&app, entity));
    assert!(!thread.handle().read().snapshot.selected_node_id.is_empty());
    let row = panel(&thread)
        .rows
        .into_iter()
        .find(|row| row.component == field.component && row.field_key == field.field_key)
        .unwrap();
    let open = item(
        &app,
        entity,
        "inspector-fields",
        &row.stamp,
        "field-open-asset",
    );
    click_element(&mut app, entity, open);
    settle(&mut app);
    assert!(!is_open(&app, entity));
    let snapshot = thread.handle().read().snapshot;
    assert_eq!(snapshot.selected_asset_id, asset);
    assert!(snapshot.selected_node_id.is_empty());
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

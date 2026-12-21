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

fn item(app: &App, entity: acacia_core::Entity, view: &str, key: &str, local: &str) -> acacia_ui_api::UIElementId {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    document
        .collection_item_handle(
            &app.world,
            document.element_handle(&app.world, view).unwrap(),
            &acacia_ui_mount::UISelectionKey::Text(key.into()),
            local,
        )
        .unwrap()
}

fn click_element(app: &mut App, entity: acacia_core::Entity, element: acacia_ui_api::UIElementId) {
    let point = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, element).unwrap();
        [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0]
    };
    click_at(app, point);
}

fn open_field(app: &mut App, thread: &SessionThread, entity: acacia_core::Entity, kind: &str) -> InspectorRow {
    let panel = panel(thread);
    let (index, field) = panel
        .rows
        .iter()
        .enumerate()
        .find(|(_, row)| row.editor_kind == kind)
        .unwrap();
    let view = app
        .world
        .resource::<UIDocumentStore>()
        .get(entity)
        .unwrap()
        .element_handle(&app.world, "inspector-fields")
        .unwrap();
    app.world
        .resource_mut::<acacia_ui_script::UIPresentationCommands>()
        .set_scroll_offset(view, [0.0, index as f32 * 26.0]);
    run_until_idle(app);
    let source = item(app, entity, "inspector-fields", &field.key, "field-picker");
    click_element(app, entity, source);
    assert!(is_open(app, entity));
    field.clone()
}

pub(super) fn is_open(app: &App, entity: acacia_core::Entity) -> bool {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let picker_popup = document
        .resolve(
            &app.world,
            document.element_handle(&app.world, "field-picker-popup").unwrap(),
        )
        .unwrap();
    let enum_select = document
        .resolve(
            &app.world,
            document.element_handle(&app.world, "field-enum-select").unwrap(),
        )
        .unwrap();
    let views = acacia_ui_mount::UIWorldViews::new(&app.world);
    let view = views.tree(document);
    let enum_popup = acacia_ui_mount::systems::controls::select::popup(view, enum_select).unwrap();
    view.is_open_popup(picker_popup) || view.is_open_popup(enum_popup)
}

fn is_enum_select_open(app: &App, entity: acacia_core::Entity) -> bool {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let enum_select = document
        .resolve(
            &app.world,
            document.element_handle(&app.world, "field-enum-select").unwrap(),
        )
        .unwrap();
    let views = acacia_ui_mount::UIWorldViews::new(&app.world);
    acacia_ui_mount::systems::controls::select::is_open(views.tree(document), enum_select)
}

fn enum_popup_rect(app: &App, entity: acacia_core::Entity) -> [f32; 4] {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let enum_select = document
        .resolve(
            &app.world,
            document.element_handle(&app.world, "field-enum-select").unwrap(),
        )
        .unwrap();
    let views = acacia_ui_mount::UIWorldViews::new(&app.world);
    let enum_popup = acacia_ui_mount::systems::controls::select::popup(views.tree(document), enum_select).unwrap();
    let handle = document.identify(enum_popup);
    let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, handle).unwrap();
    [rect.x, rect.y, rect.width.get(), rect.height.get()]
}

pub(super) fn choose(app: &mut App, entity: acacia_core::Entity, key: &str) {
    let element = item(app, entity, "field-options", key, "field-option");
    click_element(app, entity, element);
}

pub(super) fn filter(app: &mut App, entity: acacia_core::Entity, value: &str) {
    let source = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        acacia_ui_mount::UIActionSource::new(
            &app.world,
            document,
            document
                .resolve(
                    &app.world,
                    document.element_handle(&app.world, "picker-filter").unwrap(),
                )
                .unwrap(),
        )
    };
    type_field(app, entity, &source, value);
}

fn named(app: &App, entity: acacia_core::Entity, id: &str) -> acacia_ui_api::UIElementId {
    let store = app.world.resource::<UIDocumentStore>();
    store.get(entity).unwrap().element_handle(&app.world, id).unwrap()
}

fn rect(app: &App, entity: acacia_core::Entity, element: acacia_ui_api::UIElementId) -> [f32; 4] {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, element).unwrap();
    [rect.x, rect.y, rect.width.get(), rect.height.get()]
}

fn focused(app: &App) -> Option<acacia_ui_api::UIElementId> {
    app.world
        .resource::<acacia_ui_script::UIPresentationSnapshot>()
        .documents()[0]
        .focused
        .get()
}

/// The field popup and the field it opened from.
fn popup_and_field(app: &App, entity: acacia_core::Entity, field: &InspectorRow) -> ([f32; 4], [f32; 4]) {
    let anchor = item(app, entity, "inspector-fields", &field.key, "field-picker");
    let popup = if matches!(field.editor_kind.as_str(), "enum" | "reference-type" | "ui-style-enum") {
        enum_popup_rect(app, entity)
    } else {
        rect(app, entity, named(app, entity, "field-picker-popup"))
    };
    (popup, rect(app, entity, anchor))
}

#[test]
fn flags_picker_keeps_open_for_multiple_edits_and_escape_preserves_undo() {
    let (mut app, thread, entity) = fixture();
    attach(&thread, "RenderLayers");
    run_until_idle(&mut app);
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
    run_until_idle(&mut app);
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
    run_until_idle(&mut app);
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
    run_until_idle(&mut app);
    let before = thread.handle().read().snapshot.nodes.clone();
    let field = open_field(&mut app, &thread, entity, "enum");
    assert!(is_enum_select_open(&app, entity));
    let values = if field.option_values.is_empty() {
        &field.variants
    } else {
        &field.option_values
    };
    assert!(values.len() > 1);
    assert_eq!(focused(&app), Some(named(&app, entity, "field-enum-select")));
    viewport::keys(&mut app, &[("ArrowDown", true), ("ArrowDown", false)]);
    run_until_idle(&mut app);
    assert!(is_enum_select_open(&app, entity));
    assert_eq!(thread.handle().read().snapshot.nodes, before);
    viewport::keys(&mut app, &[("Enter", true), ("Enter", false)]);
    run_until_idle(&mut app);
    assert!(!is_enum_select_open(&app, entity));
    let current = panel(&thread)
        .rows
        .into_iter()
        .find(|row| row.component == field.component && row.field_key == field.field_key)
        .unwrap();
    assert_eq!(current.selected_index, 1);
    thread.handle().command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
    assert_eq!(thread.handle().read().snapshot.nodes, before);
    open_field(&mut app, &thread, entity, "enum");
    assert!(is_enum_select_open(&app, entity));
    click_at(&mut app, [10.0, 90.0]);
    assert!(!is_enum_select_open(&app, entity));
    assert_eq!(thread.handle().read().snapshot.nodes, before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn settings_enum_row_uses_live_select_to_edit_setting() {
    use acacia_app::{SettingsFieldDef, SettingsFieldType, SettingsSchema, SettingsSection};
    use acacia_editor::{session::EditorSession, settings_fields::SettingsCategory, state::EditorState};
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let mut state = EditorState::default();
    state.set_project("Test", root.display().to_string(), "");
    let mut session = EditorSession::from_state(state);
    let schema = SettingsSchema {
        sections: vec![SettingsSection {
            title: "Render".into(),
            fields: vec![SettingsFieldDef {
                key: "alpha_mode".into(),
                label: "Alpha Mode".into(),
                field_type: SettingsFieldType::Enum,
                tooltip: None,
                range: None,
                variants: Some(vec!["Opaque".into(), "Cutout".into(), "Blend".into()]),
            }],
        }],
    };
    session.set_settings_categories(vec![SettingsCategory::new("render", "Render", schema)]);
    assert!(session.select_project_settings().is_success());
    let thread = SessionThread::spawn(move || session).unwrap();
    let (mut app, thread, entity) = fixture_from(thread);
    let field = open_field(&mut app, &thread, entity, "enum");
    assert!(is_enum_select_open(&app, entity));
    let option = item(&app, entity, "field-enum-select", "Blend", "field-enum-option");
    click_element(&mut app, entity, option);
    assert!(!is_enum_select_open(&app, entity));
    let current = panel(&thread)
        .rows
        .into_iter()
        .find(|row| row.field_key == field.field_key)
        .unwrap();
    assert_eq!(current.value, "Blend");
    assert_eq!(current.selected_index, 2);
    app.shutdown().unwrap();
    thread.stop().unwrap();
    drop(temp);
}

#[test]
fn document_reload_discards_the_picker_and_restores_inspector_controls() {
    let (mut app, thread, entity) = fixture();
    attach(&thread, "RenderLayers");
    run_until_idle(&mut app);
    open_field(&mut app, &thread, entity, "flags");
    let before = thread.handle().read().snapshot.nodes.clone();
    let handle = app.world.get_component::<UICanvas>(entity).unwrap().document_id.clone();
    assert!(handle.reload_with(edited_document()));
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
    run_until_idle(&mut app);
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
    run_until_idle(&mut app);
    let field = open_field(&mut app, &thread, entity, "enum");
    let (popup, anchor) = popup_and_field(&app, entity, &field);
    assert_eq!(popup[2], anchor[2].max(120.0));
    assert_eq!(popup[3], (field.variants.len() as f32 * 24.0 + 2.0).min(260.0));
    let filter = named(&app, entity, "picker-filter");
    let shown = {
        let store = app.world.resource::<UIDocumentStore>();
        !acacia_ui_mount::presentation_hidden(&app.world, store.get(entity).unwrap(), filter).unwrap()
    };
    assert!(!shown);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A field popup stays as wide as its field while the inspector resizes
/// under it. The frames that measure the field again and refit the popup
/// come on their own, with no input after the resize to bring them.
#[test]
fn inspector_field_width_settles_without_further_input() {
    let (mut app, thread, entity) = fixture();
    attach(&thread, "UICanvas");
    run_until_idle(&mut app);
    let field = open_field(&mut app, &thread, entity, "enum");
    let (_, before) = popup_and_field(&app, entity, &field);
    {
        // Drag the splitter on the inspector's left 80px to the left.
        let dock = app.world.resource_mut::<acacia_editor_ui::dock::EditorDock>();
        let leaf = dock
            .frames
            .get_mut(&0)
            .unwrap()
            .leaves
            .iter_mut()
            .find(|leaf| leaf.selected_panel == "inspector")
            .unwrap();
        leaf.x -= 80.0;
        leaf.w += 80.0;
    }
    run_until_idle(&mut app);
    assert!(is_open(&app, entity));
    let (popup, anchor) = popup_and_field(&app, entity, &field);
    assert!(
        anchor[2] > before[2],
        "the field widens with the inspector: {before:?} then {anchor:?}"
    );
    assert_eq!(popup[2], anchor[2].max(120.0), "the popup follows its field's width");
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
    run_until_idle(&mut app);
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
    let open = item(&app, entity, "inspector-fields", &row.key, "field-open-asset");
    click_element(&mut app, entity, open);
    run_until_idle(&mut app);
    assert!(!is_open(&app, entity));
    let snapshot = thread.handle().read().snapshot;
    assert_eq!(snapshot.selected_asset_id, asset);
    assert!(snapshot.selected_node_id.is_empty());
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

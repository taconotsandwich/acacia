use super::*;
use acacia_editor::presentation::inspector::InspectorRow;
use acacia_ui_editor::session::UiEditing;

pub(super) fn row_point(
    app: &App,
    entity: acacia_core::Entity,
    row: &InspectorRow,
    id: &str,
) -> [f32; 2] {
    let element = fields::element(app, entity, row, id);
    let store = app.world.resource::<UiDocumentStore>();
    let rect =
        acacia_ui_mount::presentation_element_rect(&app.world, store.get(entity).unwrap(), element)
            .unwrap();
    [
        rect.x + rect.width.get() / 2.0,
        rect.y + rect.height.get() / 2.0,
    ]
}

fn counter_manifest() -> acacia_api_manifest::DescriptorManifest {
    use acacia_api_desc::{
        ComponentCategory, ComponentClassification, ComponentDimension, DescriptorKey, FieldType,
    };
    let mut descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.test.Counter").unwrap(),
        "Counter",
        "Counter",
        ComponentCategory::Custom("test".into()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
        "value",
        "Value",
        FieldType::F32
    ));
    descriptor.enableable = true;
    let mut tag = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.test.Tag").unwrap(),
        "Tag",
        "Tag",
        ComponentCategory::Custom("test".into()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    tag.fields.push(acacia_api_desc::field_descriptor!(
        "weight",
        "Weight",
        FieldType::F32
    ));
    let mut manifest = acacia_api_manifest::DescriptorManifest::new();
    manifest.components.push(descriptor);
    manifest.components.push(tag);
    manifest
}

fn component_fixture() -> (App, SessionThread, acacia_core::Entity) {
    crate::initialize_editor_registry();
    let thread = SessionThread::spawn(|| {
        let (_, mut session) = empty_editor().unwrap();
        let manifest = counter_manifest();
        session.set_component_manifest(manifest);
        assert!(session.new_world(None).is_success());
        assert!(session.create_node().is_success());
        let id = session.snapshot().selected_node_id;
        assert!(
            session
                .attach_component_to_node(&id, "Counter")
                .is_success()
        );
        assert!(
            session
                .set_node_component_field(&id, "Counter", "value", "7")
                .is_success()
        );
        session
    })
    .unwrap();
    fixture_from(thread)
}

fn component_menu(app: &mut App, thread: &SessionThread, entity: acacia_core::Entity) {
    let panel = fields::panel(thread);
    let (index, row) = panel
        .rows
        .iter()
        .enumerate()
        .find(|(_, row)| row.component == "Counter" && row.editor_kind == "section-header")
        .unwrap();
    fields::scroll(app, entity, index as f32 * 26.0);
    let point = row_point(app, entity, row, "field-menu");
    click_at(app, point);
}

fn value(thread: &SessionThread) -> Option<String> {
    fields::panel(thread)
        .rows
        .into_iter()
        .find(|row| row.component == "Counter" && row.field_key == "value")
        .map(|row| row.value)
}

#[test]
fn inspector_component_reset_remove_and_native_stale_menu_use_document_history() {
    let (mut app, thread, entity) = component_fixture();
    let original = value(&thread).unwrap();
    component_menu(&mut app, &thread, entity);
    let reset = menus::point(
        &app,
        entity,
        "inspector-component-menu",
        Some("inspector-reset-component"),
    );
    click_at(&mut app, reset);
    assert_ne!(value(&thread).unwrap(), original);
    assert!(
        thread
            .handle()
            .command(|session| session.undo())
            .unwrap()
            .is_success()
    );
    run_until_idle(&mut app);
    assert_eq!(value(&thread), Some(original.clone()));
    component_menu(&mut app, &thread, entity);
    let remove = menus::point(
        &app,
        entity,
        "inspector-component-menu",
        Some("inspector-remove-component"),
    );
    click_at(&mut app, remove);
    assert_eq!(value(&thread), None);
    thread.handle().command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
    assert_eq!(value(&thread), Some(original.clone()));

    app.world
        .resource_mut::<acacia_window::WindowMenus>()
        .set_native(true);
    component_menu(&mut app, &thread, entity);
    let request = app
        .world
        .resource_mut::<acacia_window::WindowMenus>()
        .take_context_requests()
        .pop()
        .unwrap();
    assert!(
        request
            .menu
            .item("inspector-reset-component")
            .unwrap()
            .enabled
    );
    let original_node = thread.handle().read().snapshot.selected_node_id.clone();
    thread
        .handle()
        .command(|session| session.create_node())
        .unwrap();
    app.world
        .resource_mut::<acacia_window::WindowMenus>()
        .finish_context(
            request.window,
            request.id,
            Ok(Some("inspector-remove-component".into())),
        );
    run_until_idle(&mut app);
    thread
        .handle()
        .command(move |session| session.select_node(&original_node))
        .unwrap();
    run_until_idle(&mut app);
    assert_eq!(value(&thread), Some(original));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn inspector_asset_labels_commit_cancel_and_follow_a_locked_target() {
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    thread
        .handle()
        .command(|session| session.select_asset_structure_row(""))
        .unwrap();
    run_until_idle(&mut app);
    let original = fields::panel(&thread).target.id;
    let source = named_source(&app, entity, "inspector-labels");
    type_field(&mut app, entity, &source, "ui, featured");
    submit_field(&mut app, entity, source);
    assert_eq!(fields::panel(&thread).target.asset_labels, "featured, ui");
    let source = named_source(&app, entity, "inspector-labels");
    type_field(&mut app, entity, &source, "discard");
    finish_field(
        &mut app,
        entity,
        source,
        acacia_ui_api::UiEventId::Submit.at(acacia_ui_api::UiEventPhase::Cancel),
    );
    assert_eq!(fields::panel(&thread).target.asset_labels, "featured, ui");
    thread
        .handle()
        .with_session(|session| {
            session.set_inspector_locked(true);
            let (result, path) = session.create_ui_document("Other");
            assert!(result.is_success());
            let id = session
                .snapshot()
                .assets
                .iter()
                .find(|asset| Some(&asset.path) == path.as_ref())
                .unwrap()
                .id
                .clone();
            assert!(session.select_asset(&id).is_success());
        })
        .unwrap();
    run_until_idle(&mut app);
    assert_eq!(fields::panel(&thread).target.id, original);
    let source = named_source(&app, entity, "inspector-labels");
    type_field(&mut app, entity, &source, "locked");
    submit_field(&mut app, entity, source);
    let snapshot = thread.handle().read().snapshot;
    assert_eq!(
        snapshot
            .assets
            .iter()
            .find(|asset| asset.id == original)
            .unwrap()
            .labels,
        ["locked"]
    );
    assert!(
        snapshot
            .assets
            .iter()
            .find(|asset| asset.id == snapshot.selected_asset_id)
            .unwrap()
            .labels
            .is_empty()
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

fn named_source(
    app: &App,
    entity: acacia_core::Entity,
    id: &str,
) -> acacia_ui_mount::UiActionSource {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    acacia_ui_mount::UiActionSource::new(
        document,
        document
            .resolve(document.element_handle(id).unwrap())
            .unwrap(),
    )
}

#[test]
fn inspector_component_enable_is_undoable() {
    let (mut app, thread, entity) = component_fixture();
    let section = |thread: &SessionThread| {
        fields::panel(thread)
            .rows
            .into_iter()
            .find(|row| row.component == "Counter" && row.editor_kind == "section-header")
            .unwrap()
    };
    let row = section(&thread);
    assert!(row.enabled);
    let point = row_point(&app, entity, &row, "field-section-enabled");
    click_at(&mut app, point);
    assert!(!section(&thread).enabled);
    thread.handle().command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
    assert!(section(&thread).enabled);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A section header offers its enable check only when the component's type
/// declares enablement; a component without it shows no check to press.
#[test]
fn inspector_offers_the_enable_check_only_on_enableable_components() {
    let (mut app, thread, entity) = component_fixture();
    thread
        .handle()
        .with_session(|session| {
            let id = session.snapshot().selected_node_id;
            assert!(session.attach_component_to_node(&id, "Tag").is_success());
        })
        .unwrap();
    run_until_idle(&mut app);
    for (component, offered) in [("Counter", true), ("Tag", false)] {
        let (index, row) = fields::panel(&thread)
            .rows
            .into_iter()
            .enumerate()
            .find(|(_, row)| row.component == component && row.editor_kind == "section-header")
            .unwrap();
        fields::scroll(&mut app, entity, index as f32 * 26.0);
        let check = fields::element(&app, entity, &row, "field-section-enabled");
        let store = app.world.resource::<UiDocumentStore>();
        assert_eq!(
            acacia_ui_mount::presentation_visible(store.get(entity).unwrap(), check).unwrap(),
            offered,
            "{component}"
        );
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn inspector_script_enable_and_remove_are_undoable() {
    let (temp, mut app, thread, entity) = asset_preview::project_fixture();
    let manifest = temp
        .path()
        .join("preview/builds/editor/debug/scripts-native/native_behavior_manifest.json");
    std::fs::create_dir_all(manifest.parent().unwrap()).unwrap();
    use acacia_api_desc::{
        ComponentCategory, ComponentClassification, ComponentDimension, DescriptorKey,
    };
    let descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("script://Rust/test::Mover").unwrap(),
        "Mover",
        "Mover",
        ComponentCategory::Scripting,
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    std::fs::write(
        manifest,
        serde_json::json!({
            "schemaVersion": 1,
            "behaviors": [{ "fullName": "test::Mover", "name": "Mover",
                "typeId": 73, "callbackMask": 1, "descriptor": descriptor }]
        })
        .to_string(),
    )
    .unwrap();
    thread
        .handle()
        .with_session(|session| {
            assert!(session.reload_native_script_behaviors().is_success());
            assert!(session.create_node().is_success());
            let id = session.snapshot().selected_node_id;
            let result = session.attach_script_to_node(&id, "test::Mover");
            assert!(result.is_success(), "{result:?}");
        })
        .unwrap();
    run_until_idle(&mut app);
    let section = |thread: &SessionThread| {
        fields::panel(thread)
            .rows
            .into_iter()
            .find(|row| row.script && row.editor_kind == "section-header")
    };
    let row = section(&thread).unwrap();
    assert!(row.enabled);
    let point = row_point(&app, entity, &row, "field-section-enabled");
    click_at(&mut app, point);
    assert!(!section(&thread).unwrap().enabled);
    thread.handle().command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
    let row = section(&thread).unwrap();
    assert!(row.enabled);
    let point = row_point(&app, entity, &row, "field-menu");
    click_at(&mut app, point);
    let point = menus::point(
        &app,
        entity,
        "inspector-component-menu",
        Some("inspector-remove-script"),
    );
    click_at(&mut app, point);
    assert!(section(&thread).is_none());
    thread.handle().command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
    assert!(section(&thread).unwrap().enabled);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn inspector_override_menu_reverts_applies_and_unpacks_the_displayed_instance() {
    let (temp, mut app, thread, entity) = asset_preview::project_fixture();
    let asset_path = thread
        .handle()
        .with_session(|session| {
            session.set_component_manifest(counter_manifest());
            assert!(session.create_node().is_success());
            let node = session.snapshot().selected_node_id;
            assert!(
                session
                    .attach_component_to_node(&node, "Counter")
                    .is_success()
            );
            let (result, path) = session.create_node_asset(&node, "Instance");
            assert!(result.is_success(), "{result:?}");
            let path = path.unwrap();
            let result = session.instantiate_node_asset(&path, None);
            assert!(result.is_ok(), "{result:?}");
            path
        })
        .unwrap();
    run_until_idle(&mut app);
    assert!(thread.handle().read().snapshot.selected_is_node_instance);
    let row = fields::panel(&thread)
        .rows
        .into_iter()
        .find(|row| row.component == "Counter" && row.field_key == "value")
        .unwrap();
    let source = {
        let handle = fields::element(&app, entity, &row, "field-value");
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        acacia_ui_mount::UiActionSource::new(document, document.resolve(handle).unwrap())
    };
    type_field(&mut app, entity, &source, "9");
    submit_field(&mut app, entity, source);
    assert_eq!(value(&thread).unwrap().parse::<f32>().unwrap(), 9.0);
    let choose = |app: &mut App, command| {
        let point = menus::point(app, entity, "inspector-overrides", None);
        click_at(app, point);
        let point = menus::point(app, entity, "inspector-overrides-menu", Some(command));
        click_at(app, point);
    };
    choose(&mut app, "inspector-revert");
    assert_eq!(value(&thread).unwrap().parse::<f32>().unwrap(), 0.0);
    thread.handle().command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
    assert_eq!(value(&thread).unwrap().parse::<f32>().unwrap(), 9.0);
    let path = temp.path().join("preview").join(asset_path);
    let before = std::fs::read(&path).unwrap();
    choose(&mut app, "inspector-apply");
    assert_ne!(std::fs::read(&path).unwrap(), before);
    assert_eq!(value(&thread).unwrap().parse::<f32>().unwrap(), 9.0);
    choose(&mut app, "inspector-unpack");
    assert!(!thread.handle().read().snapshot.selected_is_node_instance);
    assert_eq!(value(&thread).unwrap().parse::<f32>().unwrap(), 9.0);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// An overridden instance's section header shows its modified mark clear of
/// the enable toggle and the component menu beside it, for one selected node
/// and for several, whose header shows the toggle alone.
#[test]
fn a_modified_section_header_keeps_its_mark_clear_of_the_enable_toggle() {
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    let ids = thread
        .handle()
        .with_session(|session| {
            session.set_component_manifest(counter_manifest());
            assert!(session.create_node().is_success());
            let node = session.snapshot().selected_node_id;
            assert!(
                session
                    .attach_component_to_node(&node, "Counter")
                    .is_success()
            );
            let (result, path) = session.create_node_asset(&node, "Instance");
            assert!(result.is_success(), "{result:?}");
            let result = session.instantiate_node_asset(&path.unwrap(), None);
            assert!(result.is_ok(), "{result:?}");
            let instance = session.snapshot().selected_node_id;
            assert!(
                session
                    .set_node_component_field(&instance, "Counter", "value", "9")
                    .is_success()
            );
            [instance, node]
        })
        .unwrap();
    run_until_idle(&mut app);
    let clear = |app: &App, controls: &[&str]| {
        let header = fields::panel(&thread)
            .rows
            .into_iter()
            .find(|row| row.editor_kind == "section-header" && row.component == "Counter")
            .unwrap();
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let shown = |id: &str| {
            let element = fields::element(app, entity, &header, id);
            assert!(
                acacia_ui_mount::presentation_visible(document, element).unwrap(),
                "{id}"
            );
            let rect =
                acacia_ui_mount::presentation_element_rect(&app.world, document, element).unwrap();
            (rect.x, rect.x + rect.width.get())
        };
        let mark = shown("field-modified");
        for id in controls {
            let control = shown(id);
            assert!(
                mark.1 <= control.0 || control.1 <= mark.0,
                "{id}: {mark:?} {control:?}"
            );
        }
    };
    clear(&app, &["field-section-enabled", "field-menu"]);
    thread
        .handle()
        .command(move |session| session.select_nodes(&ids))
        .unwrap();
    run_until_idle(&mut app);
    clear(&app, &["field-section-enabled"]);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

use super::*;
use acacia_editor::presentation::asset_structure::AssetStructurePanel;

fn row_source(app: &App, entity: acacia_core::Entity, key: &str, local: &str) -> acacia_ui_mount::UIActionSource {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let tree = document.element_handle(&app.world, "asset-structure").unwrap();
    let element = document
        .collection_item_handle(
            &app.world,
            tree,
            &acacia_ui_mount::UISelectionKey::Text(key.into()),
            local,
        )
        .unwrap();
    acacia_ui_mount::UIActionSource::new(&app.world, document, document.resolve(&app.world, element).unwrap())
}

fn context(app: &mut App, entity: acacia_core::Entity, key: &str) {
    let source = row_source(app, entity, key, "structure-row");
    let point = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, source.element).unwrap();
        [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0]
    };
    let frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, point, &["RightButton"]);
    app.update();
    pointer_frame(app, point, false);
    run_until_idle(app);
}

fn command(app: &mut App, entity: acacia_core::Entity, id: &str) {
    let (popup, key) = if id == "structure-add" {
        ("structure-menu", "submenu:structure-add-menu")
    } else if id.starts_with("structure-insert-") {
        ("structure-add-menu", id)
    } else {
        ("structure-menu", id)
    };
    let point = menus::point(app, entity, popup, Some(key));
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let target = acacia_ui_mount::hit_test_canvas_at(&app.world, document, point);
        let views = acacia_ui_mount::UIWorldViews::new(&app.world);
        assert_eq!(
            target,
            document
                .resolve(
                    &app.world,
                    document
                        .collection_item_handle(
                            &app.world,
                            document.element_handle(&app.world, popup).unwrap(),
                            &acacia_ui_mount::UISelectionKey::Text(key.into()),
                            "menu-command"
                        )
                        .unwrap()
                )
                .ok(),
            "{id} is not clickable at {point:?}: {:?}",
            target.map(|node| views.tree(document).id(node).map(str::to_owned))
        );
    }
    click_at(app, point);
}

#[test]
fn native_structure_menu_inserts_through_document_history() {
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    asset_preview::show(&mut app, "world-hierarchy", "asset-structure");
    app.world.resource_mut::<acacia_window::WindowMenus>().set_native(true);
    run_until_idle(&mut app);
    let panel = AssetStructurePanel::from_snapshot(&thread.handle().read().snapshot);
    let before = panel.rows.len();
    context(&mut app, entity, &panel.rows[0].id);
    let request = app
        .world
        .resource_mut::<acacia_window::WindowMenus>()
        .take_context_requests()
        .pop()
        .unwrap();
    assert!(request.menu.item("structure-insert-label").unwrap().enabled);
    app.world.resource_mut::<acacia_window::WindowMenus>().finish_context(
        request.window,
        request.id,
        Ok(Some("structure-insert-label".into())),
    );
    run_until_idle(&mut app);
    assert_eq!(
        AssetStructurePanel::from_snapshot(&thread.handle().read().snapshot)
            .rows
            .len(),
        before + 1
    );
    thread.handle().command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
    assert_eq!(
        AssetStructurePanel::from_snapshot(&thread.handle().read().snapshot)
            .rows
            .len(),
        before
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn structure_context_insertion_duplication_and_deletion_use_document_history() {
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    asset_preview::show(&mut app, "world-hierarchy", "asset-structure");
    let panel = AssetStructurePanel::from_snapshot(&thread.handle().read().snapshot);
    let original = panel.rows.len();
    let target = panel.rows[0].id.clone();
    context(&mut app, entity, &target);
    assert_eq!(
        thread
            .handle()
            .read()
            .snapshot
            .presentation
            .structure_selection
            .element_id,
        target
    );
    command(&mut app, entity, "structure-add");
    command(&mut app, entity, "structure-insert-label");
    let panel = AssetStructurePanel::from_snapshot(&thread.handle().read().snapshot);
    assert_eq!(panel.rows.len(), original + 1);
    let inserted = panel.selected_id;
    context(&mut app, entity, &inserted);
    command(&mut app, entity, "structure-duplicate");
    let panel = AssetStructurePanel::from_snapshot(&thread.handle().read().snapshot);
    assert_eq!(
        panel.rows.len(),
        original + 2,
        "{:?}",
        thread
            .handle()
            .read()
            .snapshot
            .console_entries
            .iter()
            .rev()
            .take(3)
            .collect::<Vec<_>>()
    );
    assert_ne!(panel.selected_id, inserted);
    context(&mut app, entity, &panel.selected_id);
    command(&mut app, entity, "structure-delete");
    assert_eq!(
        AssetStructurePanel::from_snapshot(&thread.handle().read().snapshot)
            .rows
            .len(),
        original + 1
    );
    thread.handle().command(|session| session.undo()).unwrap();
    assert_eq!(
        AssetStructurePanel::from_snapshot(&thread.handle().read().snapshot)
            .rows
            .len(),
        original + 2
    );
    thread.handle().command(|session| session.undo()).unwrap();
    thread.handle().command(|session| session.undo()).unwrap();
    assert_eq!(
        AssetStructurePanel::from_snapshot(&thread.handle().read().snapshot)
            .rows
            .len(),
        original
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn inline_structure_rename_edits_html_id_and_escape_discards_the_draft() {
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    asset_preview::show(&mut app, "world-hierarchy", "asset-structure");
    let snapshot = thread.handle().read().snapshot;
    let panel = AssetStructurePanel::from_snapshot(&snapshot);
    let target = panel.selected_id;
    let asset = snapshot.assets.iter().find(|asset| asset.id == panel.asset_id).unwrap();
    let source_file = std::path::Path::new(&snapshot.project_path).join(&asset.path);
    let before = std::fs::read_to_string(&source_file).unwrap();
    context(&mut app, entity, &target);
    command(&mut app, entity, "structure-rename");
    assert!(
        thread.handle().read().snapshot.presentation.rename.is_some(),
        "rename did not start: {:?}",
        thread
            .handle()
            .read()
            .snapshot
            .console_entries
            .iter()
            .rev()
            .take(3)
            .collect::<Vec<_>>()
    );
    let input = row_source(&app, entity, &target, "structure-rename-input");
    let focused = app
        .world
        .resource::<acacia_ui_script::UIPresentationSnapshot>()
        .documents()[0]
        .focused
        .get();
    assert_eq!(focused, Some(input.element));
    type_field(&mut app, entity, &input, "hero");
    assert_eq!(std::fs::read_to_string(&source_file).unwrap(), before);
    submit_field(&mut app, entity, input);
    let after = std::fs::read_to_string(&source_file).unwrap();
    assert!(after.contains("id=\"hero\""));
    assert!(after.contains(&format!("acacia-id=\"{target}\"")));
    context(&mut app, entity, &target);
    command(&mut app, entity, "structure-rename");
    let input = row_source(&app, entity, &target, "structure-rename-input");
    type_field(&mut app, entity, &input, "discarded");
    finish_field(
        &mut app,
        entity,
        input,
        acacia_ui_api::UIEventId::Submit.at(acacia_ui_api::UIEventPhase::Cancel),
    );
    assert_eq!(std::fs::read_to_string(&source_file).unwrap(), after);
    thread.handle().command(|session| session.undo()).unwrap();
    assert_eq!(std::fs::read_to_string(&source_file).unwrap(), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Slint's structure filter is a `FlatField` bound to the filter its edits
/// set (`asset_structure.slint` 198-206): Escape puts that bound text back,
/// so the text and the rows it filters stay, and lets go of the keyboard
/// (`flat_field.slint` 115-125).
#[test]
fn escape_in_the_structure_filter_keeps_the_filter_and_drops_focus() {
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    asset_preview::show(&mut app, "world-hierarchy", "asset-structure");
    let focused = |app: &App| {
        app.world
            .resource::<acacia_ui_script::UIPresentationSnapshot>()
            .documents()[0]
            .focused
            .get()
    };
    let shown = |app: &App| {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let field = document.element_handle(&app.world, "structure-filter").unwrap();
        let rows = acacia_ui_mount::presentation_collection(
            document,
            acacia_ui_api::UICollectionId::from_name("structure-rows"),
        )
        .map_or(0, |rows| rows.len());
        (
            acacia_ui_mount::presentation_text(&app.world, document, field).unwrap(),
            rows,
        )
    };
    let all = shown(&app).1;
    let filter = {
        let store = app.world.resource::<UIDocumentStore>();
        store
            .get(entity)
            .unwrap()
            .element_handle(&app.world, "structure-filter")
            .unwrap()
    };
    let at = menus::point(&app, entity, "structure-filter", None);
    click_at(&mut app, at);
    assert_eq!(focused(&app), Some(filter), "a click focuses the filter");
    hierarchy_rows::type_text(&mut app, "zz");
    let filtered = shown(&app);
    assert_eq!(filtered.0, "zz");
    assert!(filtered.1 < all, "the filter hides rows");
    viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]);
    assert_eq!(shown(&app), filtered);
    let snapshot = thread.handle().read().snapshot;
    assert_eq!(snapshot.presentation.asset_structure.filter, "zz");
    assert_eq!(focused(&app), None);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

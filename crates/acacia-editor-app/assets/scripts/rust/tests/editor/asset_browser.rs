use super::*;

fn rect(
    app: &App,
    entity: acacia_core::Entity,
    id: &str,
    key: Option<&str>,
) -> acacia_ui_api::UiElementRect {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let element = if let Some(key) = key {
        document
            .collection_item_handle(
                document.element_handle("assets").unwrap(),
                &acacia_ui::UiSelectionKey::Text(key.into()),
                id,
            )
            .unwrap()
    } else {
        document.element_handle(id).unwrap()
    };
    acacia_ui::presentation_element_rect(&app.world, document, element).unwrap()
}

fn click_item(app: &mut App, entity: acacia_core::Entity, key: &str) {
    let rect = rect(app, entity, "asset-entry", Some(key));
    click_at(
        app,
        [
            rect.x + rect.width.get() / 2.0,
            rect.y + rect.height.get() / 2.0,
        ],
    );
}

#[test]
fn folder_tiles_scope_assets_and_filtering_keeps_the_selected_asset() {
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    let snapshot = thread.handle().read().snapshot;
    let asset = snapshot
        .assets
        .iter()
        .find(|asset| asset.id == snapshot.selected_asset_id)
        .unwrap();
    thread
        .handle()
        .command(|session| session.set_asset_browser_folder(""))
        .unwrap();
    settle(&mut app);
    let folder = acacia_editor::asset_tree::asset_parent_folder(&asset.path);
    let first = folder.split('/').next().unwrap();
    click_item(&mut app, entity, &format!("folder:{first}"));
    assert_eq!(thread.handle().read().snapshot.asset_browser_folder, first);
    click_item(&mut app, entity, &format!("asset:{}", asset.id));
    assert_eq!(thread.handle().read().snapshot.selected_asset_id, asset.id);
    let input = {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let field = document.element_handle("asset-filter").unwrap();
        acacia_ui::UiActionSource::new(document, document.resolve(field).unwrap())
    };
    type_field(&mut app, entity, &input, "no-matching-asset");
    assert_eq!(thread.handle().read().snapshot.selected_asset_id, asset.id);
    {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        assert!(!acacia_ui::presentation_collection(
            document,
            acacia_ui_api::UiCollectionId::from_name("assets")
        )
        .unwrap()
        .iter()
        .any(|row| row.key == acacia_ui::UiSelectionKey::Text(format!("asset:{}", asset.id))));
    }
    type_field(&mut app, entity, &input, "");
    settle(&mut app);
    assert!(
        rect(
            &app,
            entity,
            "asset-entry",
            Some(&format!("asset:{}", asset.id))
        )
        .width
        .get()
            > 0.0
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn density_slider_reflows_the_same_assets_and_folder_splitter_clamps() {
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    let key = format!(
        "asset:{}",
        thread.handle().read().snapshot.selected_asset_id
    );
    let slider = rect(&app, entity, "asset-zoom", None);
    let y = slider.y + slider.height.get() / 2.0;
    pointer_frame(&mut app, [slider.x + 10.0, y], true);
    pointer_frame(&mut app, [slider.x - 10.0, y], true);
    pointer_frame(&mut app, [slider.x - 10.0, y], false);
    settle(&mut app);
    assert!(thread
        .handle()
        .read()
        .snapshot
        .presentation
        .assets
        .is_list());
    assert_eq!(
        rect(&app, entity, "asset-entry", Some(&key)).height.get(),
        acacia_editor_theme::ROW_HEIGHT
    );
    pointer_frame(&mut app, [slider.x + 10.0, y], true);
    pointer_frame(&mut app, [slider.x + slider.width.get() + 10.0, y], true);
    pointer_frame(&mut app, [slider.x + slider.width.get() + 10.0, y], false);
    settle(&mut app);
    assert_eq!(
        thread.handle().read().snapshot.presentation.assets.zoom(),
        2.0
    );
    assert_eq!(
        rect(&app, entity, "asset-entry", Some(&key)).width.get(),
        acacia_editor_theme::ASSET_TILE_W * 2.0
    );
    let folders = rect(&app, entity, "folders", None);
    let point = [folders.x + folders.width.get() + 3.0, folders.y + 30.0];
    pointer_frame(&mut app, point, true);
    pointer_frame(&mut app, [folders.x + 10.0, point[1]], true);
    pointer_frame(&mut app, [folders.x + 10.0, point[1]], false);
    settle(&mut app);
    assert_eq!(rect(&app, entity, "folders", None).width.get(), 120.0);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

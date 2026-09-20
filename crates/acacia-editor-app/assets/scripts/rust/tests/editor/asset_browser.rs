use super::*;

pub(super) fn rect(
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
    {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        assert!(
            acacia_ui::presentation_tree_expanded(
                document,
                document.element_handle("folders").unwrap(),
                &acacia_ui::UiSelectionKey::Text(String::new()),
            )
            .unwrap(),
            "the folder tree must expose its children on first mount"
        );
    }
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
    let point = menus::point(&app, entity, "asset-filter", None);
    click_at(&mut app, point);
    app.world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .ingest(&acacia_window::WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: acacia_window::WindowEventKind::Text(acacia_window::WindowTextEvent::Committed(
                "no-matching-asset".into(),
            )),
        });
    app.update();
    app.world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .begin_frame();
    settle(&mut app);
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
    let panel = rect(&app, entity, "assets-panel", None);
    assert!(
        slider.y + slider.height.get() <= panel.y + panel.height.get() + 1.0,
        "the asset footer must remain inside its dock panel: {slider:?}, {panel:?}"
    );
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
    let knob = rect(&app, entity, "asset-zoom-knob", None);
    assert_eq!([knob.width.get(), knob.height.get()], [12.0, 12.0]);
    assert!((knob.x + knob.width.get() - slider.x - slider.width.get()).abs() < 0.1);
    viewport::keys(&mut app, &[("Home", true), ("Home", false)]);
    settle(&mut app);
    assert_eq!(
        thread.handle().read().snapshot.presentation.assets.zoom(),
        0.7
    );
    assert!((rect(&app, entity, "asset-zoom-knob", None).x - slider.x).abs() < 0.1);
    viewport::keys(&mut app, &[("End", true), ("End", false)]);
    settle(&mut app);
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

#[test]
fn thumbnail_targets_follow_filtering_panel_visibility_and_document_reload() {
    use acacia_editor_ui::thumbnails::EditorThumbnails;
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    let selected = thread.handle().read().snapshot.selected_asset_id.clone();
    let first = app
        .world
        .resource::<EditorThumbnails>()
        .targets
        .iter()
        .find(|target| target.asset == selected)
        .unwrap()
        .clone();
    thread
        .handle()
        .with_session(|session| {
            session.presentation_mut().assets.filter = "no-matching-asset".into();
        })
        .unwrap();
    settle(&mut app);
    assert!(app.world.resource::<EditorThumbnails>().targets.is_empty());
    thread
        .handle()
        .with_session(|session| session.presentation_mut().assets.filter.clear())
        .unwrap();
    settle(&mut app);
    settle(&mut app);
    assert!(!app.world.resource::<EditorThumbnails>().targets.is_empty());
    asset_preview::show(&mut app, "assets", "log");
    assert!(app.world.resource::<EditorThumbnails>().targets.is_empty());
    asset_preview::show(&mut app, "log", "assets");
    let handle = app
        .world
        .get_component::<UICanvas>(entity)
        .unwrap()
        .document
        .clone();
    assert!(handle.reload_with(load_document(include_str!("../../../../ui/editor.html"))));
    app.world
        .send_event(acacia_loader::AssetEvent::Reloaded { id: handle.id() });
    settle(&mut app);
    settle(&mut app);
    {
        let targets = &app.world.resource::<EditorThumbnails>().targets;
        assert!(targets.iter().any(|target| target.asset == selected));
        assert!(targets.iter().all(|target| target.image != first.image));
    }
    app.shutdown().unwrap();
    assert!(app.world.resource::<EditorThumbnails>().targets.is_empty());
    thread.stop().unwrap();
}

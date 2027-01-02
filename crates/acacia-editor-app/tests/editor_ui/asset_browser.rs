use super::*;
use acacia_ui_mount::engine::UICanvasDocumentHandle;

pub(super) fn rect(
    app: &App,
    entity: acacia_core::Entity,
    id: &str,
    key: Option<&str>,
) -> acacia_ui_api::UIElementRect {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let element = if let Some(key) = key {
        document
            .collection_item_handle(
                &app.world,
                document.element_handle(&app.world, "assets").unwrap(),
                &acacia_ui_mount::UISelectionKey::Text(key.into()),
                id,
            )
            .unwrap()
    } else {
        document.element_handle(&app.world, id).unwrap()
    };
    acacia_ui_mount::presentation_element_rect(&app.world, document, element).unwrap()
}

fn click_item(app: &mut App, entity: acacia_core::Entity, key: &str) {
    let rect = rect(app, entity, "asset-entry", Some(key));
    click_at(app, [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0]);
}

fn click_folder(app: &mut App, entity: acacia_core::Entity, key: &str) {
    let rect = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let element = document
            .collection_item_handle(
                &app.world,
                document.element_handle(&app.world, "folders").unwrap(),
                &acacia_ui_mount::UISelectionKey::Text(key.into()),
                "folder-row",
            )
            .unwrap();
        acacia_ui_mount::presentation_element_rect(&app.world, document, element).unwrap()
    };
    let point = [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0];
    click_at(app, point);
}

#[test]
fn folder_tiles_scope_assets_and_filtering_keeps_the_selected_asset() {
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    // Slint lists every folder flat, indented by depth, under "Assets".
    assert_eq!(menu_items::row_text(&app, entity, "folders", "", "name"), "Assets");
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
    run_until_idle(&mut app);
    let folder = acacia_editor::asset_tree::asset_parent_folder(&asset.path);
    let first = folder.split('/').next().unwrap();
    let folder_name_x = |key: &str| {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let row = document
            .resolve(
                &app.world,
                document
                    .collection_item_handle(
                        &app.world,
                        document.element_handle(&app.world, "folders").unwrap(),
                        &acacia_ui_mount::UISelectionKey::Text(key.into()),
                        "folder-row",
                    )
                    .unwrap(),
            )
            .unwrap();
        let views = acacia_ui_mount::UIWorldViews::new(&app.world);
        let view = views.tree(document);
        let label = view.element_children(row).next().unwrap();
        (
            view.style(label).margin.left,
            document.layout_rect(&app.world, label).unwrap().x(),
        )
    };
    let (root_margin, root_x) = folder_name_x("");
    let (child_margin, child_x) = folder_name_x(first);
    assert_eq!(root_margin, acacia_ui_style::LengthPercentageAuto::Px(0.0));
    assert_eq!(child_margin, acacia_ui_style::LengthPercentageAuto::Px(12.0));
    assert_eq!(child_x - root_x, 12.0);
    // One click on a folder row opens it, as Slint's folder pane does.
    click_folder(&mut app, entity, &folder);
    assert_eq!(thread.handle().read().snapshot.asset_browser_folder, folder);
    assert_eq!(
        menu_items::row_text(&app, entity, "folders", &folder, "fill"),
        "selected"
    );
    click_folder(&mut app, entity, "");
    assert_eq!(thread.handle().read().snapshot.asset_browser_folder, "");
    click_item(&mut app, entity, &format!("folder:{first}"));
    assert_eq!(thread.handle().read().snapshot.asset_browser_folder, first);
    click_item(&mut app, entity, &format!("asset:{}", asset.id));
    assert_eq!(thread.handle().read().snapshot.selected_asset_id, asset.id);
    let input = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let field = document.element_handle(&app.world, "asset-filter").unwrap();
        acacia_ui_mount::UIActionSource::new(&app.world, document, document.resolve(&app.world, field).unwrap())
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
    run_until_idle(&mut app);
    assert_eq!(thread.handle().read().snapshot.selected_asset_id, asset.id);
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        assert!(
            !acacia_ui_mount::presentation_collection(document, acacia_ui_api::UICollectionId::from_name("assets"))
                .unwrap()
                .iter()
                .any(|row| row.key == acacia_ui_mount::UISelectionKey::Text(format!("asset:{}", asset.id)))
        );
    }
    // A filtered browser lists matching assets alone, never folder tiles.
    assert!(
        !super::activity::rows(&app, entity, "assets")
            .iter()
            .any(|row| matches!(&row.key, acacia_ui_mount::UISelectionKey::Text(key) if key.starts_with("folder:")))
    );
    type_field(&mut app, entity, &input, "");
    run_until_idle(&mut app);
    assert!(
        rect(&app, entity, "asset-entry", Some(&format!("asset:{}", asset.id)))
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
    let key = format!("asset:{}", thread.handle().read().snapshot.selected_asset_id);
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
    run_until_idle(&mut app);
    assert!(thread.handle().read().snapshot.presentation.assets.is_list());
    assert_eq!(
        rect(&app, entity, "asset-entry", Some(&key)).height.get(),
        acacia_editor_theme::ASSET_GRID_ROW_HEIGHT
    );
    pointer_frame(&mut app, [slider.x + 10.0, y], true);
    pointer_frame(&mut app, [slider.x + slider.width.get() + 10.0, y], true);
    pointer_frame(&mut app, [slider.x + slider.width.get() + 10.0, y], false);
    run_until_idle(&mut app);
    assert_eq!(thread.handle().read().snapshot.presentation.assets.zoom(), 2.0);
    let thumb = |app: &App| {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let node = document
            .resolve(&app.world, document.element_handle(&app.world, "asset-zoom").unwrap())
            .unwrap();
        acacia_ui_mount::systems::controls::slider_thumb_rect(&app.world, document, node).unwrap()
    };
    let knob = thumb(&app);
    assert_eq!([knob.width(), knob.height()], [12.0, 12.0]);
    assert!((knob.x() + knob.width() - slider.x - slider.width.get()).abs() < 0.1);
    viewport::keys(&mut app, &[("Home", true), ("Home", false)]);
    run_until_idle(&mut app);
    assert_eq!(thread.handle().read().snapshot.presentation.assets.zoom(), 0.7);
    assert!((thumb(&app).x() - slider.x).abs() < 0.1);
    viewport::keys(&mut app, &[("End", true), ("End", false)]);
    run_until_idle(&mut app);
    assert_eq!(
        rect(&app, entity, "asset-entry", Some(&key)).width.get(),
        acacia_editor_theme::ASSET_TILE_W * 2.0
    );
    let folders = rect(&app, entity, "folders", None);
    let point = [folders.x + folders.width.get() + 3.0, folders.y + 30.0];
    pointer_frame(&mut app, point, true);
    pointer_frame(&mut app, [folders.x + 10.0, point[1]], true);
    pointer_frame(&mut app, [folders.x + 10.0, point[1]], false);
    run_until_idle(&mut app);
    assert_eq!(rect(&app, entity, "folders", None).width.get(), 120.0);
    let point = [folders.x + 120.0, folders.y + 30.0];
    pointer_frame(&mut app, point, true);
    pointer_frame(&mut app, [folders.x + 500.0, point[1]], true);
    pointer_frame(&mut app, [folders.x + 500.0, point[1]], false);
    run_until_idle(&mut app);
    assert_eq!(rect(&app, entity, "folders", None).width.get(), 400.0);
    let splitter = rect(&app, entity, "asset-splitter", None);
    assert_eq!(
        splitter.x + splitter.width.get() / 2.0,
        folders.x + 400.0,
        "the splitter's hairline follows the folder pane"
    );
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
    run_until_idle(&mut app);
    assert!(app.world.resource::<EditorThumbnails>().targets.is_empty());
    thread
        .handle()
        .with_session(|session| session.presentation_mut().assets.filter.clear())
        .unwrap();
    run_until_idle(&mut app);
    run_until_idle(&mut app);
    assert!(!app.world.resource::<EditorThumbnails>().targets.is_empty());
    asset_preview::show(&mut app, "assets", "log");
    assert!(app.world.resource::<EditorThumbnails>().targets.is_empty());
    asset_preview::show(&mut app, "log", "assets");
    let handle = app
        .world
        .get_component::<UICanvas>(entity)
        .unwrap()
        .document_id_handle()
        .clone();
    assert!(acacia_loader::engine::handle_reload_with(&handle, edited_document()));
    app.world
        .send_event(acacia_loader::AssetEvent::Reloaded { id: handle.id() });
    run_until_idle(&mut app);
    run_until_idle(&mut app);
    {
        let targets = &app.world.resource::<EditorThumbnails>().targets;
        assert!(targets.iter().any(|target| target.asset == selected));
        assert!(targets.iter().all(|target| target.image != first.image));
    }
    app.shutdown().unwrap();
    assert!(app.world.resource::<EditorThumbnails>().targets.is_empty());
    thread.stop().unwrap();
}

#[test]
fn selecting_another_asset_keeps_every_thumbnail_target() {
    use acacia_editor_ui::thumbnails::EditorThumbnails;
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    let targets = |app: &App| {
        app.world
            .resource::<EditorThumbnails>()
            .targets
            .iter()
            .map(|target| (target.asset.clone(), target.image))
            .collect::<Vec<_>>()
    };
    let before = targets(&app);
    let selected = thread.handle().read().snapshot.selected_asset_id.clone();
    let other = before
        .iter()
        .map(|(asset, _)| asset.clone())
        .find(|asset| *asset != selected)
        .expect("a second asset shows a thumbnail");
    let chosen = other.clone();
    thread
        .handle()
        .command(move |session| session.select_asset(&chosen))
        .unwrap();
    // Each frame on its own: a single frame without targets detaches every
    // image, which the settled state would no longer show.
    for frame in 0..4 {
        app.update();
        assert_eq!(targets(&app), before, "targets {frame} frames after selecting");
    }
    assert_eq!(
        menu_items::row_text(&app, entity, "assets", &format!("asset:{other}"), "class"),
        "selected"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

fn zoom(thread: &SessionThread) -> f32 {
    thread.handle().read().snapshot.presentation.assets.zoom()
}

fn open_zoom_input(app: &mut App, entity: acacia_core::Entity) -> acacia_ui_mount::UIActionSource {
    let point = menus::point(app, entity, "asset-zoom", None);
    click_at(app, point);
    click_at(app, point);
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let field = document.element_handle(&app.world, "asset-zoom-input").unwrap();
    assert_eq!(
        document.focused_node,
        Some(document.resolve(&app.world, field).unwrap())
    );
    assert_eq!(
        acacia_ui_mount::presentation_binding(document, acacia_ui_api::UIBindingId::from_name("asset-zoom-editing"),)
            .unwrap(),
        Some(acacia_ui_mount::UIBindingValue::boolean(true)),
    );
    acacia_ui_mount::UIActionSource::new(&app.world, document, document.resolve(&app.world, field).unwrap())
}

#[test]
fn density_inline_edit_clamps_on_submit_and_blur_and_escape_discards_the_draft() {
    let (mut app, thread, entity) = fixture();
    let input = open_zoom_input(&mut app, entity);
    let before = zoom(&thread);
    type_field(&mut app, entity, &input, "9");
    assert_eq!(zoom(&thread), before, "typing must not reflow the asset tiles");
    viewport::keys(&mut app, &[("Enter", true), ("Enter", false)]);
    run_until_idle(&mut app);
    assert_eq!(zoom(&thread), 2.0);
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        assert_eq!(
            document.focused_node,
            Some(
                document
                    .resolve(&app.world, document.element_handle(&app.world, "asset-zoom").unwrap())
                    .unwrap()
            )
        );
    }
    let input = open_zoom_input(&mut app, entity);
    let before = zoom(&thread);
    type_field(&mut app, entity, &input, "1.9");
    viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]);
    run_until_idle(&mut app);
    assert_eq!(zoom(&thread), before);
    let input = open_zoom_input(&mut app, entity);
    type_field(&mut app, entity, &input, "0.1");
    let point = menus::point(&app, entity, "asset-filter", None);
    click_at(&mut app, point);
    assert_eq!(zoom(&thread), 0.7, "leaving the field commits its clamped draft");
    let input = open_zoom_input(&mut app, entity);
    let before = zoom(&thread);
    type_field(&mut app, entity, &input, "NaN");
    viewport::keys(&mut app, &[("Enter", true), ("Enter", false)]);
    run_until_idle(&mut app);
    assert_eq!(zoom(&thread), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn density_drag_cancellation_restores_live_preview_and_ignores_the_remaining_drag() {
    let (mut app, thread, entity) = fixture();
    let slider = rect(&app, entity, "asset-zoom", None);
    let before = zoom(&thread);
    let start = [slider.x + 20.0, slider.y + slider.height.get() / 2.0];
    let end = [slider.x + slider.width.get() + 20.0, start[1]];
    pointer_frame(&mut app, start, true);
    pointer_frame(&mut app, end, true);
    run_until_idle(&mut app);
    assert_eq!(zoom(&thread), 2.0);
    viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]);
    run_until_idle(&mut app);
    assert_eq!(zoom(&thread), before);
    pointer_frame(&mut app, start, true);
    run_until_idle(&mut app);
    assert_eq!(
        zoom(&thread),
        before,
        "a cancelled pointer cannot start a second edit while held"
    );
    pointer_frame(&mut app, start, false);
    run_until_idle(&mut app);
    assert_eq!(zoom(&thread), before);
    pointer_frame(&mut app, start, true);
    pointer_frame(&mut app, end, true);
    run_until_idle(&mut app);
    assert_eq!(zoom(&thread), 2.0);
    // Slint keeps the press when its window loses focus, and the platform
    // still reports the release to this window.
    window_focus(&mut app, false);
    app.update();
    run_until_idle(&mut app);
    assert_eq!(zoom(&thread), 2.0, "the drag outlives its window's focus");
    pointer_frame(&mut app, end, false);
    run_until_idle(&mut app);
    window_focus(&mut app, true);
    viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]);
    run_until_idle(&mut app);
    assert_eq!(zoom(&thread), 2.0, "the release committed the drag");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn hiding_or_reloading_the_asset_panel_discards_its_inline_draft() {
    let (mut app, thread, entity) = fixture();
    let input = open_zoom_input(&mut app, entity);
    let before = zoom(&thread);
    type_field(&mut app, entity, &input, "1.9");
    asset_preview::show(&mut app, "assets", "log");
    submit_field(&mut app, entity, input);
    assert_eq!(zoom(&thread), before);
    asset_preview::show(&mut app, "log", "assets");
    let input = open_zoom_input(&mut app, entity);
    let before = zoom(&thread);
    type_field(&mut app, entity, &input, "1.9");
    let handle = app
        .world
        .get_component::<UICanvas>(entity)
        .unwrap()
        .document_id_handle()
        .clone();
    assert!(acacia_loader::engine::handle_reload_with(&handle, edited_document()));
    app.world
        .send_event(acacia_loader::AssetEvent::Reloaded { id: handle.id() });
    run_until_idle(&mut app);
    run_until_idle(&mut app);
    assert_eq!(zoom(&thread), before);
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    assert_eq!(
        acacia_ui_mount::presentation_binding(document, acacia_ui_api::UIBindingId::from_name("asset-zoom-editing"))
            .unwrap(),
        Some(acacia_ui_mount::UIBindingValue::boolean(false)),
    );
    drop(store);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

fn entry(app: &App, entity: acacia_core::Entity, key: &str) -> acacia_core::Entity {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    document
        .collection_item_handle(
            &app.world,
            document.element_handle(&app.world, "assets").unwrap(),
            &acacia_ui_mount::UISelectionKey::Text(key.into()),
            "asset-entry",
        )
        .unwrap()
}

/// Slint's tile names its asset with the kind and state, a list row names
/// it alone, and a folder tile counts its assets.
#[test]
fn asset_tiles_and_rows_say_what_they_hold() {
    use acacia_editor::presentation::assets::asset_state_label;
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    let snapshot = thread.handle().read().snapshot;
    let asset = snapshot
        .assets
        .iter()
        .find(|asset| asset.id == snapshot.selected_asset_id)
        .unwrap()
        .clone();
    let key = format!("asset:{}", asset.id);
    let tile = entry(&app, entity, &key);
    assert_eq!(
        tooltips::hint(&mut app, entity, tile),
        Some(format!(
            "{} ({} / {})",
            asset.name,
            asset.kind,
            asset_state_label(&asset.lifecycle_state)
        ))
    );
    thread
        .handle()
        .with_session(|session| session.presentation_mut().assets.set_list(true))
        .unwrap();
    run_until_idle(&mut app);
    let row = entry(&app, entity, &key);
    assert_eq!(tooltips::hint(&mut app, entity, row), Some(asset.name));
    thread
        .handle()
        .with_session(|session| {
            session.presentation_mut().assets.set_list(false);
            session.set_asset_browser_folder("")
        })
        .unwrap();
    run_until_idle(&mut app);
    let folder = acacia_editor::asset_tree::asset_parent_folder(&asset.path);
    let first = folder.split('/').next().unwrap();
    let tile = entry(&app, entity, &format!("folder:{first}"));
    let words = tooltips::hint(&mut app, entity, tile).unwrap();
    assert!(
        words.ends_with(" asset") || words.ends_with(" assets") || words == "Folder",
        "{words}"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

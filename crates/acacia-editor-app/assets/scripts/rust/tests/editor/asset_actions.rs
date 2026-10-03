use super::*;
use acacia_editor_ui::platform::{EditorPlatform, PlatformRequest};

pub(super) fn context(app: &mut App, entity: acacia_core::Entity, asset: Option<&str>) {
    let key = asset.map(|id| format!("asset:{id}"));
    let rect = asset_browser::rect(
        app,
        entity,
        if asset.is_some() {
            "asset-entry"
        } else {
            "asset-scroll"
        },
        key.as_deref(),
    );
    let point = if asset.is_some() {
        [
            rect.x + rect.width.get() / 2.0,
            rect.y + rect.height.get() / 2.0,
        ]
    } else {
        [
            rect.x + rect.width.get() - 20.0,
            rect.y + rect.height.get() - 15.0,
        ]
    };
    let frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, point, &["RightButton"]);
    app.update();
    pointer_frame(app, point, false);
    settle(app);
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    assert_eq!(
        document.view().is_open_popup(
            document
                .resolve(document.element_handle("asset-context").unwrap())
                .unwrap()
        ),
        !app.world.resource::<acacia_window::WindowMenus>().native()
    );
}

fn command(app: &mut App, entity: acacia_core::Entity, popup: &str, key: &str) {
    let point = menus::point(app, entity, popup, Some(key));
    click_at(app, point);
}

#[test]
fn native_asset_menu_forwards_file_requests_and_respects_modal_ownership() {
    use acacia_window::WindowMenus;
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    app.world.resource_mut::<WindowMenus>().set_native(true);
    settle(&mut app);
    let snapshot = thread.handle().read().snapshot;
    let asset = snapshot
        .assets
        .iter()
        .find(|asset| asset.id == snapshot.selected_asset_id)
        .unwrap();
    let source = std::path::Path::new(&snapshot.project_path).join(&asset.path);
    for blocked in [false, true] {
        context(&mut app, entity, Some(&asset.id));
        let request = app
            .world
            .resource_mut::<WindowMenus>()
            .take_context_requests()
            .pop()
            .unwrap();
        assert_eq!(request.menu.id, "asset-context");
        app.world.resource_mut::<EditorPlatform>().dialog_open = blocked;
        assert!(app.world.resource_mut::<WindowMenus>().finish_context(
            request.window,
            request.id,
            Ok(Some("asset-reveal".into()))
        ));
        settle(&mut app);
        let result = app.world.resource_mut::<EditorPlatform>().requests.pop();
        if blocked {
            assert!(result.is_none());
        } else {
            assert!(
                matches!(result, Some(PlatformRequest::AssetSource { path, reveal: true }) if path == source)
            );
        }
    }
    app.world.resource_mut::<EditorPlatform>().dialog_open = false;
    context(&mut app, entity, Some(&asset.id));
    let request = app
        .world
        .resource_mut::<WindowMenus>()
        .take_context_requests()
        .pop()
        .unwrap();
    assert!(app.world.resource_mut::<WindowMenus>().finish_context(
        request.window,
        request.id,
        Ok(None)
    ));
    settle(&mut app);
    assert!(source.exists());
    assert!(app.world.resource::<EditorPlatform>().requests.is_empty());
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn asset_context_deletes_the_clicked_source_and_undo_restores_it() {
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    let snapshot = thread.handle().read().snapshot;
    let asset = snapshot
        .assets
        .iter()
        .find(|asset| asset.id == snapshot.selected_asset_id)
        .unwrap();
    let source = std::path::Path::new(&snapshot.project_path).join(&asset.path);
    let before = std::fs::read(&source).unwrap();
    context(&mut app, entity, Some(&asset.id));
    command(&mut app, entity, "asset-context", "asset-delete");
    assert!(!source.exists());
    let result = thread.handle().command(|session| session.undo()).unwrap();
    assert!(result.is_success(), "{result:?}");
    assert_eq!(std::fs::read(&source).unwrap(), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn background_context_reuses_creation_commands_and_density_state() {
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    let count = thread.handle().read().snapshot.assets.len();
    context(&mut app, entity, None);
    command(
        &mut app,
        entity,
        "asset-context",
        "submenu:asset-context-create",
    );
    command(
        &mut app,
        entity,
        "asset-context-create",
        "asset:ui-document",
    );
    assert!(thread.handle().read().snapshot.assets.len() > count);
    context(&mut app, entity, None);
    command(
        &mut app,
        entity,
        "asset-context",
        "submenu:asset-context-view",
    );
    command(&mut app, entity, "asset-context-view", "asset-list");
    assert!(thread
        .handle()
        .read()
        .snapshot
        .presentation
        .assets
        .is_list());
    context(&mut app, entity, None);
    command(
        &mut app,
        entity,
        "asset-context",
        "submenu:asset-context-view",
    );
    command(&mut app, entity, "asset-context-view", "asset-grid");
    assert_eq!(
        thread.handle().read().snapshot.presentation.assets.zoom(),
        1.0
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn asset_file_requests_capture_the_source_and_a_stale_menu_cannot_delete_another_asset() {
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    let snapshot = thread.handle().read().snapshot;
    let asset = snapshot
        .assets
        .iter()
        .find(|asset| asset.id == snapshot.selected_asset_id)
        .unwrap();
    let source = std::path::Path::new(&snapshot.project_path).join(&asset.path);
    for (key, expected_reveal) in [("asset-open", false), ("asset-reveal", true)] {
        context(&mut app, entity, Some(&asset.id));
        command(&mut app, entity, "asset-context", key);
        let request = app
            .world
            .resource_mut::<EditorPlatform>()
            .requests
            .pop()
            .unwrap();
        let PlatformRequest::AssetSource { path, reveal } = request else {
            panic!("asset source request")
        };
        assert_eq!(path, source);
        assert_eq!(reveal, expected_reveal);
    }
    context(&mut app, entity, Some(&asset.id));
    command(&mut app, entity, "asset-context", "asset-move");
    let request = app
        .world
        .resource_mut::<EditorPlatform>()
        .requests
        .pop()
        .unwrap();
    let PlatformRequest::MoveAsset(selection) = request else {
        panic!("move request")
    };
    thread
        .handle()
        .with_session(|session| {
            assert!(session
                .create_and_select_asset(acacia_editor::session::AssetCreation::UiDocument)
                .is_success());
        })
        .unwrap();
    let other = thread.handle().read().snapshot.selected_asset_id.clone();
    let destination = source.with_file_name("moved.html");
    let path = destination.clone();
    let result = thread
        .handle()
        .command(move |session| selection.finish(session, &path))
        .unwrap();
    assert!(result.is_success(), "{result:?}");
    assert!(destination.exists());
    assert!(!source.exists());
    settle(&mut app);
    context(&mut app, entity, Some(&asset.id));
    thread
        .handle()
        .command(move |session| session.select_asset(&other))
        .unwrap();
    command(&mut app, entity, "asset-context", "asset-delete");
    assert!(destination.exists());
    assert!(thread
        .handle()
        .read()
        .snapshot
        .assets
        .iter()
        .any(|entry| entry.id == asset.id));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

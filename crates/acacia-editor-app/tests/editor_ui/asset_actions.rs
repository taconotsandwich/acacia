use super::*;
use acacia_editor::session::EditorJobStatus;
use acacia_editor_ui::platform::{EditorPlatform, PlatformRequest};

pub(super) fn context(app: &mut App, entity: acacia_core::Entity, asset: Option<&str>) {
    let key = asset.map(|id| format!("asset:{id}"));
    let rect = asset_browser::rect(
        app,
        entity,
        if asset.is_some() { "asset-entry" } else { "asset-scroll" },
        key.as_deref(),
    );
    let point = if asset.is_some() {
        [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0]
    } else {
        [rect.x + rect.width.get() - 20.0, rect.y + rect.height.get() - 15.0]
    };
    let mut frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, point, &["RightButton"]);
    app.update();
    pointer_frame(app, point, false);
    run_until_idle(app);
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let views = acacia_ui_mount::UIWorldViews::new(&app.world);
    let popup = document
        .resolve(
            &app.world,
            document.element_handle(&app.world, "asset-context").unwrap(),
        )
        .unwrap();
    assert_eq!(
        views.tree(document).is_open_popup(popup),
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
    run_until_idle(&mut app);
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
        run_until_idle(&mut app);
        let result = app.world.resource_mut::<EditorPlatform>().requests.pop();
        if blocked {
            assert!(result.is_none());
        } else {
            assert!(
                matches!(result, Some(PlatformRequest::AssetSource { relative, path, reveal: true }) if path == source && relative == asset.path)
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
    assert!(
        app.world
            .resource_mut::<WindowMenus>()
            .finish_context(request.window, request.id, Ok(None))
    );
    run_until_idle(&mut app);
    assert!(source.exists());
    assert!(app.world.resource::<EditorPlatform>().requests.is_empty());
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// [`asset_preview::project_fixture`] over live services, whose import worker
/// finishes nothing until a session frame runs.
fn live_project() -> (tempfile::TempDir, App, SessionThread, acacia_core::Entity) {
    let temp = tempfile::tempdir().unwrap();
    let session = asset_preview::project_session(&temp.path().join("preview"));
    let (app, thread, entity) = service_fixture_with(session);
    (temp, app, thread, entity)
}

/// The label and status of each job, once the session has served every
/// message sent before.
fn jobs(thread: &SessionThread) -> Vec<(String, EditorJobStatus)> {
    let jobs = thread.handle().with_session(|session| session.jobs()).unwrap();
    jobs.into_iter().map(|job| (job.label, job.status)).collect()
}

#[test]
fn asset_context_reimports_the_clicked_source_as_a_job() {
    let (_temp, mut app, thread, entity) = live_project();
    let snapshot = thread.handle().read().snapshot;
    let asset = snapshot
        .assets
        .iter()
        .find(|asset| asset.id == snapshot.selected_asset_id)
        .unwrap();
    let name = asset.path.rsplit('/').next().unwrap();
    context(&mut app, entity, Some(&asset.id));
    command(&mut app, entity, "asset-context", "asset-reimport");
    let started = jobs(&thread);
    assert_eq!(started.len(), 1, "{started:?}");
    assert_eq!(started[0].0, format!("Import {name}"));
    assert!(matches!(
        started[0].1,
        EditorJobStatus::Queued | EditorJobStatus::Running
    ));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn the_assets_menu_reimports_the_changed_sources_as_a_job() {
    use acacia_window::WindowMenus;
    let (_temp, mut app, thread, _) = live_project();
    let reimport = |app: &mut App| {
        let mut menus = app.world.resource_mut::<WindowMenus>();
        assert!(menus.activate(PRIMARY_WINDOW_ID, "asset:reimport-stale", false));
        run_until_idle(app);
    };
    let snapshot = thread.handle().read().snapshot;
    let asset = snapshot
        .assets
        .iter()
        .find(|asset| asset.id == snapshot.selected_asset_id)
        .unwrap();
    let source = std::path::Path::new(&snapshot.project_path).join(&asset.path);
    let before = jobs(&thread);
    assert!(before.is_empty(), "{before:?}");
    std::fs::write(&source, std::fs::read_to_string(&source).unwrap() + "\n").unwrap();
    reimport(&mut app);
    let started = jobs(&thread);
    assert_eq!(started.len(), 1, "{started:?}");
    assert!(started[0].0.starts_with("Import "), "{started:?}");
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
    command(&mut app, entity, "asset-context", "submenu:asset-context-create");
    command(&mut app, entity, "asset-context-create", "asset:ui-document");
    // Messages are served in order: once this answers, the creation ran.
    thread.handle().with_session(|_| ()).unwrap();
    assert!(thread.handle().read().snapshot.assets.len() > count);
    context(&mut app, entity, None);
    command(&mut app, entity, "asset-context", "submenu:asset-context-view");
    command(&mut app, entity, "asset-context-view", "asset-list");
    assert!(thread.handle().read().snapshot.presentation.assets.is_list());
    context(&mut app, entity, None);
    command(&mut app, entity, "asset-context", "submenu:asset-context-view");
    command(&mut app, entity, "asset-context-view", "asset-grid");
    assert_eq!(thread.handle().read().snapshot.presentation.assets.zoom(), 1.0);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn creating_an_asset_keeps_the_window_drawing_while_the_session_imports_it() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    let handle = thread.handle();
    context(&mut app, entity, None);
    command(&mut app, entity, "asset-context", "submenu:asset-context-create");
    let (release, held) = std::sync::mpsc::channel::<()>();
    let (entered, busy) = std::sync::mpsc::channel();
    let released = std::sync::Arc::new(AtomicBool::new(false));
    // A long submitted command, such as an import, holds the session thread.
    handle.submit(move |_| {
        entered.send(()).unwrap();
        let _ = held.recv();
        acacia_editor::session::EditorCommandResult::no_op("Held.", "assets", Vec::new())
    });
    busy.recv().unwrap();
    // A frame that waited for the session would wait for this release.
    let (stop, stopped) = std::sync::mpsc::channel::<()>();
    let watchdog = {
        let released = released.clone();
        std::thread::spawn(move || {
            if stopped.recv_timeout(std::time::Duration::from_secs(20)).is_err() {
                released.store(true, Ordering::SeqCst);
            }
            let _ = release.send(());
        })
    };
    command(&mut app, entity, "asset-context-create", "asset:material");
    run_until_idle(&mut app);
    let waited = released.load(Ordering::SeqCst);
    let _ = stop.send(());
    watchdog.join().unwrap();
    assert!(!waited, "the window drew its frames while the session was busy");
    handle.with_session(|_| ()).unwrap();
    run_until_idle(&mut app);
    let snapshot = handle.read().snapshot;
    let selected = snapshot
        .assets
        .iter()
        .find(|asset| asset.id == snapshot.selected_asset_id)
        .unwrap();
    assert!(
        selected.path.starts_with("assets/materials/Material") && selected.path.ends_with(".acaciadata"),
        "{}",
        selected.path
    );
    assert_eq!(snapshot.asset_browser_folder, "materials");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// Creating an asset and selecting it are one undo step, named for the
/// creation. Undoing it takes the asset's tile away with the selection and
/// leaves the step to Redo, which brings the tile back selected.
#[test]
fn undoing_a_created_asset_takes_its_tile_away_and_offers_redo() {
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    let handle = thread.handle();
    let before = handle.read().snapshot.selected_asset_id.clone();
    context(&mut app, entity, None);
    command(&mut app, entity, "asset-context", "submenu:asset-context-create");
    command(&mut app, entity, "asset-context-create", "asset:material");
    handle.with_session(|_| ()).unwrap();
    run_until_idle(&mut app);
    let snapshot = handle.read().snapshot;
    let created = snapshot
        .assets
        .iter()
        .find(|asset| asset.id == snapshot.selected_asset_id)
        .unwrap()
        .clone();
    let key = format!("asset:{}", created.id);
    let stem = std::path::Path::new(&created.path).file_stem().unwrap();
    assert_eq!(snapshot.undo_label, format!("Create {}", stem.display()));
    assert_eq!(menu_items::row_text(&app, entity, "assets", &key, "class"), "selected");
    handle.command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
    let snapshot = handle.read().snapshot;
    assert_eq!(snapshot.selected_asset_id, before);
    let tile = acacia_ui_mount::UISelectionKey::Text(key.as_str().into());
    assert!(activity::rows(&app, entity, "assets").iter().all(|row| row.key != tile));
    assert!(snapshot.can_redo, "the undone creation is there to redo");
    handle.command(|session| session.redo()).unwrap();
    run_until_idle(&mut app);
    assert_eq!(handle.read().snapshot.selected_asset_id, created.id);
    assert_eq!(menu_items::row_text(&app, entity, "assets", &key, "class"), "selected");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn asset_file_requests_capture_the_source_and_a_stale_menu_cannot_delete_another_asset() {
    let (_temp, mut app, thread, entity) = live_project();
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
        let request = app.world.resource_mut::<EditorPlatform>().requests.pop().unwrap();
        let PlatformRequest::AssetSource { relative, path, reveal } = request else {
            panic!("asset source request")
        };
        assert_eq!(relative, asset.path);
        assert_eq!(path, source);
        assert_eq!(reveal, expected_reveal);
    }
    context(&mut app, entity, Some(&asset.id));
    command(&mut app, entity, "asset-context", "asset-move");
    let request = app.world.resource_mut::<EditorPlatform>().requests.pop().unwrap();
    let PlatformRequest::MoveAsset(selection) = request else {
        panic!("move request")
    };
    thread
        .handle()
        .with_session(|session| {
            assert!(
                session
                    .create_and_select_asset(acacia_editor::session::AssetCreation::Template {
                        kind: "ui-document",
                        template: ""
                    })
                    .is_success()
            );
        })
        .unwrap();
    let other = thread.handle().read().snapshot.selected_asset_id.clone();
    let destination = source.with_file_name("moved.html");
    let path = destination.clone();
    let result = thread
        .handle()
        .with_services(move |services| selection.finish(services, &path))
        .unwrap();
    assert!(result.is_success(), "{result:?}");
    assert!(destination.exists());
    assert!(!source.exists());
    run_until_idle(&mut app);
    context(&mut app, entity, Some(&asset.id));
    thread
        .handle()
        .command(move |session| session.select_asset(&other))
        .unwrap();
    command(&mut app, entity, "asset-context", "asset-delete");
    assert!(destination.exists());
    assert!(
        thread
            .handle()
            .read()
            .snapshot
            .assets
            .iter()
            .any(|entry| entry.id == asset.id)
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// An item of a menu chooses as it is clicked while a submenu of that menu
/// is still open beside it: Slint hands the press to the menu under the
/// pointer and closes the submenu, so New Material creates the material.
#[test]
fn an_item_clicked_while_a_sibling_submenu_is_open_runs() {
    let (_temp, mut app, thread, entity) = asset_preview::project_fixture();
    let handle = thread.handle();
    let count = handle.read().snapshot.assets.len();
    context(&mut app, entity, None);
    command(&mut app, entity, "asset-context", "submenu:asset-context-create");
    command(&mut app, entity, "asset-context-create", "submenu:asset-context-data");
    {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let views = acacia_ui_mount::UIWorldViews::new(&app.world);
        let data = document.element_handle(&app.world, "asset-context-data").unwrap();
        assert!(
            views
                .tree(document)
                .is_open_popup(document.resolve(&app.world, data).unwrap())
        );
    }
    command(&mut app, entity, "asset-context-create", "asset:material");
    handle.with_session(|_| ()).unwrap();
    run_until_idle(&mut app);
    let snapshot = handle.read().snapshot;
    assert_eq!(snapshot.assets.len(), count + 1);
    assert_eq!(snapshot.asset_browser_folder, "materials");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn declared_asset_actions_filter_by_extension_in_top_and_context_menus() {
    use acacia_editor_host::managed_editor::{
        AssetActionDeclaration, CommandDeclaration, presentation::EditorDeclarationSnapshot,
    };
    use acacia_editor_ui::authoring::EditorAuthoring;
    use acacia_window::WindowMenus;

    let (_temp, mut app, thread, entity) = live_project();
    app.world.resource_mut::<WindowMenus>().set_native(true);
    let declarations = thread
        .handle()
        .with_services(|services| {
            let mut managed = services.managed_editor().borrow_mut();
            for (id, path, name, extensions) in [
                (
                    "menu:Assets/Inspect Html",
                    "Assets/Inspect Html",
                    "Inspect Html",
                    vec![".html".to_string()],
                ),
                (
                    "menu:Assets/Inspect Model",
                    "Assets/Inspect Model",
                    "Inspect Model",
                    vec![".glb".to_string()],
                ),
            ] {
                managed.commands.push(CommandDeclaration {
                    id: id.into(),
                    display_name: name.into(),
                    category: "Assets".into(),
                    description: String::new(),
                });
                managed.asset_actions.push(AssetActionDeclaration {
                    id: id.into(),
                    menu_path: path.into(),
                    display_name: name.into(),
                    extensions,
                    icon_id: "document".into(),
                    order: 0,
                    command_id: Some(id.into()),
                });
            }
            drop(managed);
            EditorDeclarationSnapshot::from_services(services)
        })
        .unwrap();
    app.world.resource_mut::<EditorAuthoring>().declarations = declarations;
    run_until_idle(&mut app);

    let snapshot = thread.handle().read().snapshot;
    let html_asset = snapshot
        .assets
        .iter()
        .find(|asset| asset.path.ends_with(".html"))
        .expect("fixture has an html asset");
    assert!(
        menu_items::item(&app, "managed:menu:Assets/Inspect Html")
            .expect("html action in top Assets menu")
            .enabled
    );
    assert!(
        !menu_items::item(&app, "managed:menu:Assets/Inspect Model")
            .expect("model action in top Assets menu")
            .enabled,
        "non-matching extension action must be disabled in top Assets menu"
    );

    context(&mut app, entity, Some(&html_asset.id));
    let request = app
        .world
        .resource_mut::<WindowMenus>()
        .take_context_requests()
        .pop()
        .unwrap();
    assert!(
        request
            .menu
            .item("managed:menu:Assets/Inspect Html")
            .is_some_and(|item| item.enabled),
        "matching declared asset action must appear enabled in right-click context menu"
    );
    assert!(
        request.menu.item("managed:menu:Assets/Inspect Model").is_none(),
        "non-matching declared asset action must be hidden from right-click context menu"
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

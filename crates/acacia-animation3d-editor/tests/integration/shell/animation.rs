use super::*;
use acacia_animation3d_editor::session::AnimationEditing;
use acacia_editor::session::EditorSession;
use acacia_ui_mount::engine::UICanvasDocumentHandle;

fn project_fixture() -> (
    tempfile::TempDir,
    App,
    SessionThread,
    acacia_core::Entity,
    std::path::PathBuf,
) {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("animation");
    let source = root.join("assets/animations/idle.acaciadata");
    let thread = SessionThread::spawn(move || {
        EditorSession::create_project(&root, None).unwrap();
        let path = root.join("animation.acaprj");
        let mut manifest = std::fs::read_to_string(&path)
            .unwrap()
            .parse::<toml_edit::DocumentMut>()
            .unwrap();
        for package in ["acacia-animation2d", "acacia-animation3d"] {
            manifest["engine"]["packages"]["enabled"]
                .as_array_mut()
                .unwrap()
                .push(package);
        }
        std::fs::write(path, manifest.to_string()).unwrap();
        let (_, mut session) = acacia_editor_host::project_init::open_project(&root).unwrap();
        let relative = "assets/animations/idle.acaciadata";
        let path = root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            path,
            r#"type = "acacia.animation2d.spriteanimationclip"
schema = "acacia.sprite_animation_clip"
name = "idle"
repeat_count = 0
direction = "forward"
[[frames]]
sprite = "sprites/hero.png#sprite/idle0"
duration = 0.125
[[frames]]
sprite = "sprites/hero.png#sprite/idle1"
duration = 0.125
"#,
        )
        .unwrap();
        let registered = session.register_asset(relative);
        assert!(registered.is_success(), "{registered:?}");
        let asset = session
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == relative)
            .cloned()
            .unwrap()
            .id;
        assert!(session.select_asset(&asset).is_success());
        session
    })
    .unwrap();
    let (mut app, thread, entity) = fixture_from(thread);
    asset_preview::show(&mut app, "assets", "animation");
    run_until_idle(&mut app);
    (temp, app, thread, entity, source)
}

pub(super) fn text_value(app: &App, entity: acacia_core::Entity, id: &str) -> String {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let element = document.element_handle(&app.world, id).unwrap();
    acacia_ui_mount::presentation_text(&app.world, document, element).unwrap()
}

pub(super) fn type_value(app: &mut App, entity: acacia_core::Entity, id: &str, text: &str) {
    let point = menus::point(app, entity, id, None);
    click_at(app, point);
    viewport::keys(app, &[("End", true), ("End", false)]);
    viewport::keys(
        app,
        &[
            ("ShiftLeft", true),
            ("Home", true),
            ("Home", false),
            ("ShiftLeft", false),
        ],
    );
    let mut frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.ingest(&acacia_window::WindowEvent {
        id: PRIMARY_WINDOW_ID,
        kind: acacia_window::WindowEventKind::Text(acacia_window::WindowTextEvent::Committed(text.into())),
    });
    app.update();
    app.world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .begin_frame();
    run_until_idle(app);
    assert_eq!(text_value(app, entity, id), text);
}

#[test]
fn animation_timing_fields_commit_on_enter_or_blur_and_preserve_history() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    assert_eq!(text_value(&app, entity, "animation-sample-rate"), "8");
    let before = std::fs::read(&source).unwrap();
    type_value(&mut app, entity, "animation-sample-rate", "12");
    assert_eq!(std::fs::read(&source).unwrap(), before);
    viewport::keys(&mut app, &[("Enter", true), ("Enter", false)]);
    let after_rate = std::fs::read(&source).unwrap();
    assert_ne!(after_rate, before);
    assert_eq!(
        thread
            .handle()
            .read()
            .snapshot
            .animation_panel
            .as_ref()
            .unwrap()
            .sample_rate,
        12.0
    );
    let duration = menus::point(&app, entity, "animation-key-duration", None);
    click_at(&mut app, duration);
    viewport::keys(&mut app, &[("Enter", true), ("Enter", false)]);
    assert_eq!(std::fs::read(&source).unwrap(), after_rate);
    type_value(&mut app, entity, "animation-key-duration", "0.25");
    let point = menus::point(&app, entity, "animation-sample-rate", None);
    click_at(&mut app, point);
    assert_eq!(
        thread
            .handle()
            .read()
            .snapshot
            .animation_selection
            .selected
            .as_ref()
            .unwrap()
            .duration,
        0.25
    );
    let after_duration = std::fs::read(&source).unwrap();
    thread.handle().command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), after_rate);
    thread.handle().command(|session| session.redo()).unwrap();
    run_until_idle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), after_duration);
    type_value(&mut app, entity, "animation-key-duration", "invalid");
    viewport::keys(&mut app, &[("Enter", true), ("Enter", false)]);
    assert_eq!(std::fs::read(&source).unwrap(), after_duration);
    assert_eq!(text_value(&app, entity, "animation-key-duration"), "0.25");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn animation_key_selection_and_scrubbing_do_not_edit_source() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    let before = std::fs::read(&source).unwrap();
    let point = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let key = document
            .collection_item_handle(
                &app.world,
                document.element_handle(&app.world, "animation-keys").unwrap(),
                &acacia_ui_mount::UISelectionKey::Text("1".into()),
                "animation-key",
            )
            .unwrap();
        let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, key).unwrap();
        [rect.x + 11.0, rect.y + rect.height.get() / 2.0]
    };
    click_at(&mut app, point);
    assert_eq!(
        thread
            .handle()
            .read()
            .snapshot
            .animation_selection
            .selected
            .as_ref()
            .unwrap()
            .index,
        1
    );
    assert_eq!(thread.handle().read().snapshot.animation_selection.playhead, 0.125);
    let (start, end) = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let rect = acacia_ui_mount::presentation_element_rect(
            &app.world,
            document,
            document.element_handle(&app.world, "animation-scrub").unwrap(),
        )
        .unwrap();
        (
            [rect.x + rect.width.get() * 0.25, rect.y + 16.0],
            [rect.x + rect.width.get() * 0.75, rect.y + 16.0],
        )
    };
    pointer_frame(&mut app, start, true);
    pointer_frame(&mut app, end, true);
    run_until_idle(&mut app);
    assert!((thread.handle().read().snapshot.animation_selection.playhead - 0.1875).abs() < 0.001);
    viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]);
    pointer_frame(&mut app, start, true);
    pointer_frame(&mut app, start, false);
    run_until_idle(&mut app);
    assert!((thread.handle().read().snapshot.animation_selection.playhead - 0.1875).abs() < 0.001);
    // A scrub outlives its window's focus, as Slint's press does: one that
    // starts without focus, or loses it, still follows the pointer.
    for focus_lost_mid_drag in [false, true] {
        window_focus(&mut app, focus_lost_mid_drag);
        click_at(&mut app, point);
        assert_eq!(thread.handle().read().snapshot.animation_selection.playhead, 0.125);
        pointer_frame(&mut app, start, true);
        if focus_lost_mid_drag {
            window_focus(&mut app, false);
            run_until_idle(&mut app);
        }
        pointer_frame(&mut app, end, true);
        run_until_idle(&mut app);
        assert!(
            (thread.handle().read().snapshot.animation_selection.playhead - 0.1875).abs() < 0.001,
            "{focus_lost_mid_drag}"
        );
        pointer_frame(&mut app, end, false);
        run_until_idle(&mut app);
    }
    assert_eq!(std::fs::read(&source).unwrap(), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn animation_drafts_cancel_on_escape_hide_and_selection_change() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    let before = std::fs::read(&source).unwrap();
    for reason in ["escape", "hide", "key"] {
        type_value(&mut app, entity, "animation-key-duration", "0.75");
        match reason {
            "escape" => viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]),
            "hide" => asset_preview::show(&mut app, "animation", "assets"),
            "key" => {
                thread
                    .handle()
                    .with_session(|session| session.select_animation_key(1))
                    .unwrap();
                run_until_idle(&mut app);
                viewport::keys(&mut app, &[("Enter", true), ("Enter", false)]);
            }
            _ => unreachable!(),
        }
        assert_eq!(std::fs::read(&source).unwrap(), before, "{reason}");
        if reason == "hide" {
            asset_preview::show(&mut app, "assets", "animation");
        }
        run_until_idle(&mut app);
        assert_eq!(text_value(&app, entity, "animation-key-duration"), "0.125");
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn animation_asset_switch_and_ui_reload_discard_old_timing_drafts() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    let before = std::fs::read(&source).unwrap();
    type_value(&mut app, entity, "animation-sample-rate", "24");
    let clip = thread
        .handle()
        .with_session(|session| {
            let (created, path) = session.create_animation_clip("Take", 2.0, 30.0);
            assert!(created.is_success(), "{created:?}");
            let path = path.unwrap();
            let snapshot = session.snapshot();
            let asset = snapshot.assets.iter().find(|asset| asset.path == path).unwrap();
            assert!(session.select_asset(&asset.id).is_success());
            std::path::Path::new(&snapshot.project_path).join(path)
        })
        .unwrap();
    let authored = std::fs::read(&clip).unwrap();
    run_until_idle(&mut app);
    viewport::keys(&mut app, &[("Enter", true), ("Enter", false)]);
    assert_eq!(text_value(&app, entity, "animation-sample-rate"), "30");
    assert_eq!(std::fs::read(&source).unwrap(), before);
    assert_eq!(std::fs::read(&clip).unwrap(), authored);
    assert!(
        !thread
            .handle()
            .read()
            .snapshot
            .animation_selection
            .key_duration_editable
    );
    type_value(&mut app, entity, "animation-sample-rate", "60");
    viewport::keys(&mut app, &[("Enter", true), ("Enter", false)]);
    assert_eq!(
        thread
            .handle()
            .read()
            .snapshot
            .animation_panel
            .as_ref()
            .unwrap()
            .sample_rate,
        60.0
    );
    thread.handle().command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
    assert_eq!(std::fs::read(&clip).unwrap(), authored);
    type_value(&mut app, entity, "animation-sample-rate", "48");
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
    viewport::keys(&mut app, &[("Enter", true), ("Enter", false)]);
    assert_eq!(std::fs::read(&clip).unwrap(), authored);
    assert_eq!(text_value(&app, entity, "animation-sample-rate"), "30");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

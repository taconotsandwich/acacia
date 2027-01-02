use super::*;
use acacia_editor::session::{AssetCreation, EditorSession};
use acacia_tweening_editor::session::TweenControls;

fn tween_fixture() -> (
    tempfile::TempDir,
    App,
    SessionThread,
    acacia_core::Entity,
    std::path::PathBuf,
) {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().to_path_buf();
    std::fs::create_dir(root.join("assets")).unwrap();
    std::fs::write(
        root.join("test-project.acaprj"),
        "[engine.packages]\nenabled = [\"acacia-tweening\"]\n",
    )
    .unwrap();
    let thread = SessionThread::spawn(move || {
        let (mut session, _) = EditorSession::open_project(&root, None).unwrap();
        assert!(session.new_world(None).is_success());
        assert!(session.create_and_select_asset(AssetCreation::Tween).is_success());
        session
    })
    .unwrap();
    let (mut app, thread, entity) = fixture_from(thread);
    asset_preview::show(&mut app, "assets", "timeline");
    run_until_idle(&mut app);
    let snapshot = thread.handle().read().snapshot;
    let view = snapshot.timeline_panel.as_ref().unwrap();
    assert!(view.is_tween);
    let path = temp
        .path()
        .join(&snapshot.assets.iter().find(|a| a.id == view.asset_id).unwrap().path);
    (temp, app, thread, entity, path)
}

#[test]
fn tween_composition_buttons_use_native_offsets_and_undo() {
    let (_temp, mut app, thread, entity, path) = tween_fixture();
    let original = std::fs::read(&path).unwrap();
    for button in ["append", "join"] {
        let point = menus::point(&app, entity, &format!("timeline-tween-{button}"), None);
        click_at(&mut app, point);
    }
    let doc: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(doc["nodes"].as_array().unwrap().len(), 3);
    assert_eq!(doc["nodes"][1]["at"], 0.0);
    assert_eq!(doc["nodes"][2]["at"], 0.0);
    for _ in 0..5 {
        let point = menus::point(&app, entity, "timeline-tween-kind", None);
        click_at(&mut app, point);
    }
    let point = menus::point(&app, entity, "timeline-tween-append", None);
    click_at(&mut app, point);
    let doc: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(doc["nodes"][3]["kind"], 1);
    assert_eq!(doc["nodes"][3]["at"], 1.0);
    let revision = thread
        .handle()
        .read()
        .snapshot
        .timeline_panel
        .as_ref()
        .unwrap()
        .revision
        .clone();
    thread.handle().command(|session| session.undo()).unwrap();
    let before_stale = std::fs::read(&path).unwrap();
    let stale = thread
        .handle()
        .command(move |session| session.compose_selected_tween(&revision, "Delay", "Append", 0.))
        .unwrap();
    assert!(!stale.is_success());
    assert_eq!(std::fs::read(&path).unwrap(), before_stale);
    for _ in 0..2 {
        thread.handle().command(|session| session.undo()).unwrap();
    }
    assert_eq!(std::fs::read(&path).unwrap(), original);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

fn button(app: &mut App, entity: acacia_core::Entity, name: &str) {
    let point = menus::point(app, entity, &format!("timeline-tween-{name}"), None);
    click_at(app, point);
}

#[test]
fn every_tween_kind_button_creates_its_native_clip() {
    let (_temp, mut app, thread, entity, path) = tween_fixture();
    for (index, (kind, to_key)) in [
        (0, Some("float")),
        (0, Some("vec2")),
        (0, Some("vec3")),
        (0, Some("vec4")),
        (0, Some("quat")),
        (1, None),
        (2, None),
        (3, None),
        (0, Some("color")),
    ]
    .into_iter()
    .enumerate()
    {
        button(&mut app, entity, "append");
        let doc: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let nodes = doc["nodes"].as_array().unwrap();
        assert_eq!(nodes.len(), index + 2, "clip type {index}");
        assert_eq!(nodes[index + 1]["kind"], kind);
        if let Some(to_key) = to_key {
            assert!(
                nodes[index + 1]["to"].get(to_key).is_some(),
                "expected `{to_key}` in {:?}",
                nodes[index + 1]["to"]
            );
        }
        button(&mut app, entity, "kind");
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

fn collection_point(app: &App, entity: acacia_core::Entity, collection: &str, key: &str, child: &str) -> [f32; 2] {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let collection = document.element_handle(&app.world, collection).unwrap();
    let element = document
        .collection_item_handle(
            &app.world,
            collection,
            &acacia_ui_mount::UISelectionKey::Text(key.into()),
            child,
        )
        .unwrap();
    let rect = acacia_ui_mount::presentation_element_rect(&app.world, document, element).unwrap();
    [rect.x + rect.width.get() / 2., rect.y + rect.height.get() / 2.]
}

#[test]
fn nested_tween_insert_move_remove_use_parent_local_time() {
    let (_temp, mut app, thread, entity, path) = tween_fixture();
    for _ in 0..7 {
        button(&mut app, entity, "kind");
    }
    button(&mut app, entity, "append");
    let snapshot = thread.handle().read().snapshot;
    let nested = &snapshot.timeline_panel.as_ref().unwrap().tracks[1].id;
    let point = menus::point(&app, entity, "timeline-lanes", None);
    app.world
        .insert_resource(acacia_app::engine::TimeState::new().into_time());
    let mut frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, point, &[]);
    frames.drive_wheel(
        PRIMARY_WINDOW_ID,
        acacia_window::WindowWheel {
            unit: acacia_window::WindowWheelUnit::Lines,
            phase: acacia_window::WindowWheelPhase::Moved,
            delta: [0., -100.],
        },
    );
    host_frame(&mut app);
    app.world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .begin_frame();
    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<acacia_app::Time>())
        .advance_seconds_before_schedule(0.2);
    run_until_idle(&mut app);
    let point = collection_point(&app, entity, "timeline-tracks", nested, "timeline-track-select");
    click_at(&mut app, point);
    assert_eq!(
        &thread.handle().read().snapshot.timeline_selection.track,
        nested,
        "nested track at {point:?}"
    );
    for _ in 0..7 {
        button(&mut app, entity, "kind");
    }
    let source = {
        let store = app.world.resource::<UIDocumentStore>();
        let doc = store.get(entity).unwrap();
        let node = doc
            .resolve(
                &app.world,
                doc.element_handle(&app.world, "timeline-tween-offset").unwrap(),
            )
            .unwrap();
        acacia_ui_mount::UIActionSource::new(&app.world, doc, node)
    };
    type_field(&mut app, entity, &source, "1.25");
    button(&mut app, entity, "insert");
    let before = std::fs::read(&path).unwrap();
    let doc: serde_json::Value = serde_json::from_slice(&before).unwrap();
    assert_eq!(doc["nodes"][2]["parent"], 1);
    assert_eq!(doc["nodes"][2]["at"], 1.25);
    type_field(&mut app, entity, &source, "NaN");
    button(&mut app, entity, "insert");
    assert_eq!(std::fs::read(&path).unwrap(), before);

    let snapshot = thread.handle().read().snapshot;
    let view = snapshot.timeline_panel.as_ref().unwrap();
    let clip = &view.clips[1];
    let key = format!("{}:{}{}", clip.track_id.len(), clip.track_id, clip.id);
    let start = collection_point(&app, entity, "timeline-clips", &key, "timeline-clip-body");
    let scale = {
        let store = app.world.resource::<UIDocumentStore>();
        let doc = store.get(entity).unwrap();
        let rect = acacia_ui_mount::presentation_element_rect(
            &app.world,
            doc,
            doc.element_handle(&app.world, "timeline-ruler").unwrap(),
        )
        .unwrap();
        (rect.width.get() - 196.) / view.duration
    };
    let end = [start[0] + scale * 0.25, start[1]];
    pointer_frame(&mut app, start, true);
    pointer_frame(&mut app, end, true);
    assert_eq!(std::fs::read(&path).unwrap(), before);
    pointer_frame(&mut app, end, false);
    run_until_idle(&mut app);
    let moved = std::fs::read(&path).unwrap();
    let doc: serde_json::Value = serde_json::from_slice(&moved).unwrap();
    assert!((doc["nodes"][2]["at"].as_f64().unwrap() - 1.5).abs() < 0.001);
    let point = menus::point(&app, entity, "timeline-remove-clip", None);
    click_at(&mut app, point);
    let doc: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(doc["nodes"].as_array().unwrap().len(), 2);
    for bytes in [moved, before] {
        assert!(thread.handle().command(|session| session.undo()).unwrap().is_success());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

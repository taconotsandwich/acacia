use super::*;
use acacia_editor::session::EditorSession;
use std::path::PathBuf;

pub(super) fn project_fixture() -> (
    tempfile::TempDir,
    App,
    SessionThread,
    acacia_core::Entity,
    PathBuf,
) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("timeline");
    let source_root = root.clone();
    let thread = SessionThread::spawn(move || {
        EditorSession::create_project(&root, None).unwrap();
        let manifest_path = root.join("acacia.toml");
        let mut manifest = std::fs::read_to_string(&manifest_path)
            .unwrap()
            .parse::<toml_edit::DocumentMut>()
            .unwrap();
        manifest["engine"]["packages"]["enabled"]
            .as_array_mut()
            .unwrap()
            .push("acacia-timeline");
        std::fs::write(manifest_path, manifest.to_string()).unwrap();
        let (_, mut session) = acacia_editor_host::project_init::open_project(&root).unwrap();
        let (created, path) = session.create_timeline("Shot", 8.0);
        assert!(created.is_success(), "{created:?}");
        let path = path.unwrap();
        let id = session
            .snapshot()
            .assets
            .into_iter()
            .find(|asset| asset.path == path)
            .unwrap()
            .id;
        assert!(session.select_asset(&id).is_success());
        session
    })
    .unwrap();
    let (mut app, thread, entity) = fixture_from(thread);
    let snapshot = thread.handle().read().snapshot;
    let asset = snapshot
        .assets
        .iter()
        .find(|asset| asset.id == snapshot.selected_asset_id)
        .unwrap();
    let source = source_root.join(&asset.path);
    asset_preview::show(&mut app, "assets", "timeline");
    settle(&mut app);
    (temp, app, thread, entity, source)
}

fn clip_rect(
    app: &App,
    thread: &SessionThread,
    entity: acacia_core::Entity,
    local: &str,
) -> acacia_ui_api::UiElementRect {
    let snapshot = thread.handle().read().snapshot;
    let clip = &snapshot.timeline_panel.as_ref().unwrap().clips[0];
    let key = format!("{}:{}{}", clip.track_id.len(), clip.track_id, clip.id);
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let view = document.element_handle("timeline-clips").unwrap();
    let item = document
        .collection_item_handle(view, &acacia_ui::UiSelectionKey::Text(key), local)
        .unwrap();
    acacia_ui::presentation_element_rect(&app.world, document, item).unwrap()
}

fn scale(app: &App, entity: acacia_core::Entity) -> f32 {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let ruler = document.element_handle("timeline-ruler").unwrap();
    (acacia_ui::presentation_element_rect(&app.world, document, ruler)
        .unwrap()
        .width
        .get()
        - 196.0)
        / 8.0
}

fn add_clip(app: &mut App, entity: acacia_core::Entity) {
    for id in ["timeline-add-track", "timeline-add-clip"] {
        let point = menus::point(app, entity, id, None);
        click_at(app, point);
    }
    settle(app);
}

#[test]
fn timeline_toolbar_and_clip_gestures_use_source_history() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    assert!(thread
        .handle()
        .read()
        .snapshot
        .timeline_panel
        .as_ref()
        .unwrap()
        .clips
        .is_empty());
    add_clip(&mut app, entity);
    let snapshot = thread.handle().read().snapshot;
    let view = snapshot.timeline_panel.as_ref().unwrap();
    assert_eq!(view.tracks.len(), 1);
    assert_eq!(view.clips.len(), 1);
    let before = std::fs::read(&source).unwrap();
    let clip = clip_rect(&app, &thread, entity, "timeline-clip-body");
    let start = [
        clip.x + clip.width.get() / 2.0,
        clip.y + clip.height.get() / 2.0,
    ];
    let end = [start[0] + scale(&app, entity), start[1]];
    pointer_frame(&mut app, start, true);
    pointer_frame(&mut app, end, true);
    settle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    let preview = thread
        .handle()
        .read()
        .snapshot
        .timeline_selection
        .drag
        .as_ref()
        .unwrap()
        .range
        .start;
    assert!((preview - 1.0).abs() < 0.001);
    pointer_frame(&mut app, end, false);
    settle(&mut app);
    let moved = std::fs::read(&source).unwrap();
    assert_ne!(moved, before);
    assert!(thread
        .handle()
        .read()
        .snapshot
        .timeline_selection
        .drag
        .is_none());
    thread.handle().command(|session| session.undo()).unwrap();
    settle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    thread.handle().command(|session| session.redo()).unwrap();
    settle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), moved);
    let grip = clip_rect(&app, &thread, entity, "timeline-clip-end");
    let start = [
        grip.x + grip.width.get() / 2.0,
        grip.y + grip.height.get() / 2.0,
    ];
    let end = [start[0] + scale(&app, entity), start[1]];
    pointer_frame(&mut app, start, true);
    pointer_frame(&mut app, end, true);
    pointer_frame(&mut app, end, false);
    settle(&mut app);
    let duration = thread
        .handle()
        .read()
        .snapshot
        .timeline_panel
        .as_ref()
        .unwrap()
        .clips[0]
        .duration;
    assert!((duration - 2.0).abs() < 0.001);
    let trimmed = std::fs::read(&source).unwrap();
    let remove = menus::point(&app, entity, "timeline-remove-clip", None);
    click_at(&mut app, remove);
    assert!(thread
        .handle()
        .read()
        .snapshot
        .timeline_panel
        .as_ref()
        .unwrap()
        .clips
        .is_empty());
    thread.handle().command(|session| session.undo()).unwrap();
    settle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), trimmed);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn cancelling_or_hiding_a_timeline_drag_leaves_source_untouched() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    add_clip(&mut app, entity);
    let before = std::fs::read(&source).unwrap();
    for hide in [false, true] {
        let clip = clip_rect(&app, &thread, entity, "timeline-clip-body");
        let start = [
            clip.x + clip.width.get() / 2.0,
            clip.y + clip.height.get() / 2.0,
        ];
        let end = [start[0] + scale(&app, entity), start[1]];
        pointer_frame(&mut app, start, true);
        pointer_frame(&mut app, end, true);
        settle(&mut app);
        assert!(thread
            .handle()
            .read()
            .snapshot
            .timeline_selection
            .drag
            .is_some());
        if hide {
            asset_preview::show(&mut app, "timeline", "assets");
        } else {
            viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]);
        }
        pointer_frame(&mut app, end, false);
        settle(&mut app);
        assert!(thread
            .handle()
            .read()
            .snapshot
            .timeline_selection
            .drag
            .is_none());
        assert_eq!(std::fs::read(&source).unwrap(), before);
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn timeline_drags_outlive_their_window_focus() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    add_clip(&mut app, entity);
    // Slint keeps a press its window never had focus for, or loses focus
    // during: either drag moves the clip once the release arrives.
    for focus_lost_mid_drag in [false, true] {
        window_focus(&mut app, focus_lost_mid_drag);
        let before = std::fs::read(&source).unwrap();
        let clip = clip_rect(&app, &thread, entity, "timeline-clip-body");
        let start = [
            clip.x + clip.width.get() / 2.0,
            clip.y + clip.height.get() / 2.0,
        ];
        let end = [start[0] + scale(&app, entity), start[1]];
        pointer_frame(&mut app, start, true);
        pointer_frame(&mut app, end, true);
        settle(&mut app);
        if focus_lost_mid_drag {
            window_focus(&mut app, false);
            settle(&mut app);
        }
        assert!(
            thread
                .handle()
                .read()
                .snapshot
                .timeline_selection
                .drag
                .is_some(),
            "{focus_lost_mid_drag}"
        );
        pointer_frame(&mut app, end, false);
        settle(&mut app);
        assert!(thread
            .handle()
            .read()
            .snapshot
            .timeline_selection
            .drag
            .is_none());
        assert_ne!(
            std::fs::read(&source).unwrap(),
            before,
            "{focus_lost_mid_drag}"
        );
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn timeline_drags_end_on_context_change_and_document_reload() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    add_clip(&mut app, entity);
    let before = std::fs::read(&source).unwrap();
    let asset = thread.handle().read().snapshot.selected_asset_id.clone();
    for reason in ["selection", "reload"] {
        let clip = clip_rect(&app, &thread, entity, "timeline-clip-body");
        let start = [
            clip.x + clip.width.get() / 2.0,
            clip.y + clip.height.get() / 2.0,
        ];
        let end = [start[0] + scale(&app, entity), start[1]];
        pointer_frame(&mut app, start, true);
        pointer_frame(&mut app, end, true);
        settle(&mut app);
        assert!(thread
            .handle()
            .read()
            .snapshot
            .timeline_selection
            .drag
            .is_some());
        match reason {
            "selection" => {
                thread
                    .handle()
                    .with_session(|session| session.select_project_settings())
                    .unwrap();
            }
            "reload" => {
                let handle = app
                    .world
                    .get_component::<UICanvas>(entity)
                    .unwrap()
                    .document
                    .clone();
                let markup = include_str!("../../../../ui/editor.html")
                    .replace("Drop panels here", "Drop panels there");
                assert!(handle.reload_with(load_document(&markup)));
                app.world
                    .send_event(acacia_loader::AssetEvent::Reloaded { id: handle.id() });
            }
            _ => unreachable!(),
        }
        settle(&mut app);
        pointer_frame(&mut app, end, false);
        settle(&mut app);
        assert!(thread
            .handle()
            .read()
            .snapshot
            .timeline_selection
            .drag
            .is_none());
        assert_eq!(std::fs::read(&source).unwrap(), before, "{reason}");
        let asset = asset.clone();
        thread
            .handle()
            .with_session(move |session| session.select_asset(&asset))
            .unwrap();
        settle(&mut app);
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

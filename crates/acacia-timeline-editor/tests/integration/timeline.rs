use super::*;
use acacia_editor::session::EditorSession;
use acacia_timeline_editor::session::TimelineEditing;
use std::path::PathBuf;

pub(super) fn project_fixture() -> (
    tempfile::TempDir,
    App,
    SessionThread,
    acacia_core::Entity,
    PathBuf,
) {
    crate::initialize_editor_registry();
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
    run_until_idle(&mut app);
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
        .collection_item_handle(view, &acacia_ui_mount::UiSelectionKey::Text(key), local)
        .unwrap();
    acacia_ui_mount::presentation_element_rect(&app.world, document, item).unwrap()
}

pub(super) fn scale(app: &App, entity: acacia_core::Entity) -> f32 {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let ruler = document.element_handle("timeline-ruler").unwrap();
    (acacia_ui_mount::presentation_element_rect(&app.world, document, ruler)
        .unwrap()
        .width
        .get()
        - 196.0)
        / 8.0
}

pub(super) fn add_clip(app: &mut App, entity: acacia_core::Entity) {
    for id in ["timeline-add-track", "timeline-add-clip"] {
        let point = menus::point(app, entity, id, None);
        click_at(app, point);
    }
    run_until_idle(app);
}

#[test]
fn timeline_toolbar_and_clip_gestures_use_source_history() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    assert!(
        thread
            .handle()
            .read()
            .snapshot
            .timeline_panel
            .as_ref()
            .unwrap()
            .clips
            .is_empty()
    );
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
    run_until_idle(&mut app);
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
    run_until_idle(&mut app);
    let moved = std::fs::read(&source).unwrap();
    assert_ne!(moved, before);
    assert!(
        thread
            .handle()
            .read()
            .snapshot
            .timeline_selection
            .drag
            .is_none()
    );
    thread.handle().command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    thread.handle().command(|session| session.redo()).unwrap();
    run_until_idle(&mut app);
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
    run_until_idle(&mut app);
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
    assert!(
        thread
            .handle()
            .read()
            .snapshot
            .timeline_panel
            .as_ref()
            .unwrap()
            .clips
            .is_empty()
    );
    thread.handle().command(|session| session.undo()).unwrap();
    run_until_idle(&mut app);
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
        run_until_idle(&mut app);
        assert!(
            thread
                .handle()
                .read()
                .snapshot
                .timeline_selection
                .drag
                .is_some()
        );
        if hide {
            asset_preview::show(&mut app, "timeline", "assets");
        } else {
            viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]);
        }
        pointer_frame(&mut app, end, false);
        run_until_idle(&mut app);
        assert!(
            thread
                .handle()
                .read()
                .snapshot
                .timeline_selection
                .drag
                .is_none()
        );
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
        run_until_idle(&mut app);
        if focus_lost_mid_drag {
            window_focus(&mut app, false);
            run_until_idle(&mut app);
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
        run_until_idle(&mut app);
        assert!(
            thread
                .handle()
                .read()
                .snapshot
                .timeline_selection
                .drag
                .is_none()
        );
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
        run_until_idle(&mut app);
        assert!(
            thread
                .handle()
                .read()
                .snapshot
                .timeline_selection
                .drag
                .is_some()
        );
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
                assert!(handle.reload_with(edited_document()));
                app.world
                    .send_event(acacia_loader::AssetEvent::Reloaded { id: handle.id() });
            }
            _ => unreachable!(),
        }
        run_until_idle(&mut app);
        pointer_frame(&mut app, end, false);
        run_until_idle(&mut app);
        assert!(
            thread
                .handle()
                .read()
                .snapshot
                .timeline_selection
                .drag
                .is_none()
        );
        assert_eq!(std::fs::read(&source).unwrap(), before, "{reason}");
        let asset = asset.clone();
        thread
            .handle()
            .with_session(move |session| session.select_asset(&asset))
            .unwrap();
        run_until_idle(&mut app);
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// The rect of the element written at `selector`.
fn node_rect(
    app: &App,
    entity: acacia_core::Entity,
    selector: &str,
) -> acacia_ui_api::UiElementRect {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let node = document.dom().query_selector(selector).unwrap();
    let element = acacia_ui_mount::UiActionSource::new(document, node).element;
    acacia_ui_mount::presentation_element_rect(&app.world, document, element).unwrap()
}

/// The rect of the element `local` in the item `key` of the collection `view`.
fn item_rect(
    app: &App,
    entity: acacia_core::Entity,
    view: &str,
    key: &str,
    local: &str,
) -> acacia_ui_api::UiElementRect {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let item = document
        .collection_item_handle(
            document.element_handle(view).unwrap(),
            &acacia_ui_mount::UiSelectionKey::Text(key.into()),
            local,
        )
        .unwrap();
    acacia_ui_mount::presentation_element_rect(&app.world, document, item).unwrap()
}

fn element_rect(app: &App, entity: acacia_core::Entity, id: &str) -> acacia_ui_api::UiElementRect {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let element = document.element_handle(id).unwrap();
    acacia_ui_mount::presentation_element_rect(&app.world, document, element).unwrap()
}

/// The middle of the body of the timeline's `index`th clip.
fn clip_body(
    app: &App,
    thread: &SessionThread,
    entity: acacia_core::Entity,
    index: usize,
) -> [f32; 2] {
    let snapshot = thread.handle().read().snapshot;
    let clip = &snapshot.timeline_panel.as_ref().unwrap().clips[index];
    let key = format!("{}:{}{}", clip.track_id.len(), clip.track_id, clip.id);
    let rect = item_rect(app, entity, "timeline-clips", &key, "timeline-clip-body");
    [
        rect.x + rect.width.get() / 2.0,
        rect.y + rect.height.get() / 2.0,
    ]
}

fn selected_clip(thread: &SessionThread) -> String {
    thread
        .handle()
        .read()
        .snapshot
        .timeline_selection
        .clip
        .clone()
}

/// Slint's timeline has no deselect path (`panels/timeline.slint`): the track
/// gutter, an empty lane and Escape leave the clip selected, and only a press
/// on another clip moves the selection.
#[test]
fn only_a_press_on_another_clip_moves_the_clip_selection() {
    let (_temp, mut app, thread, entity, source) = project_fixture();
    add_clip(&mut app, entity);
    let point = menus::point(&app, entity, "timeline-add-clip", None);
    click_at(&mut app, point);
    let clips: Vec<String> = thread
        .handle()
        .read()
        .snapshot
        .timeline_panel
        .as_ref()
        .unwrap()
        .clips
        .iter()
        .map(|clip| clip.id.clone())
        .collect();
    assert_eq!(clips.len(), 2);
    let before = std::fs::read(&source).unwrap();
    let first = clip_body(&app, &thread, entity, 0);
    click_at(&mut app, first);
    assert_eq!(selected_clip(&thread), clips[0]);
    let ruler = element_rect(&app, entity, "timeline-ruler");
    for at in [
        [ruler.x + 90.0, first[1]],
        [ruler.x + ruler.width.get() - 20.0, first[1]],
        [ruler.x + ruler.width.get() / 2.0, first[1] + 40.0],
    ] {
        click_at(&mut app, at);
        assert_eq!(selected_clip(&thread), clips[0], "{at:?}");
    }
    viewport::keys(&mut app, &[("Escape", true), ("Escape", false)]);
    run_until_idle(&mut app);
    assert_eq!(selected_clip(&thread), clips[0]);
    let second = clip_body(&app, &thread, entity, 1);
    click_at(&mut app, second);
    assert_eq!(selected_clip(&thread), clips[1]);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

/// A panel's `PanelScopeHeader` row: 20 px tall, with a 120 px title.
fn scope_header(
    app: &App,
    entity: acacia_core::Entity,
    panel: &str,
) -> acacia_ui_api::UiElementRect {
    let scope = node_rect(app, entity, &format!("#{panel}-panel > .scope-header"));
    let title = node_rect(
        app,
        entity,
        &format!("#{panel}-panel > .scope-header > label"),
    );
    assert_eq!(
        [scope.height.get(), title.width.get()],
        [20.0, 120.0],
        "{panel}"
    );
    scope
}

/// The scope rows, toolbar and track gutter as `panels/timeline.slint`,
/// `panels/animation.slint` and `PanelScopeHeader` lay them out.
#[test]
fn timeline_header_toolbar_and_gutter_follow_the_slint_layout() {
    let (_temp, mut app, thread, entity, _source) = project_fixture();
    add_clip(&mut app, entity);
    let first = clip_body(&app, &thread, entity, 0);
    click_at(&mut app, first);
    let scope = scope_header(&app, entity, "timeline");
    let toolbar = node_rect(&app, entity, "#timeline-panel > .timeline-toolbar");
    assert_eq!(toolbar.y, scope.y + 20.0);
    let track = element_rect(&app, entity, "timeline-add-track");
    let clip = element_rect(&app, entity, "timeline-add-clip");
    let trash = element_rect(&app, entity, "timeline-remove-clip");
    assert_eq!(track.height.get(), 22.0);
    assert_eq!(trash.width.get(), 28.0);
    assert_eq!(clip.x, track.x + track.width.get() + 6.0);
    assert_eq!(trash.x, clip.x + clip.width.get() + 6.0);
    assert_eq!(
        trash.x + trash.width.get(),
        toolbar.x + toolbar.width.get() - 8.0
    );
    for (id, words) in [
        ("timeline-add-track", "Append a new track"),
        ("timeline-add-clip", "Append a clip to the selected track"),
        ("timeline-remove-clip", "Remove selected clip"),
    ] {
        let element = {
            let store = app.world.resource::<UiDocumentStore>();
            store.get(entity).unwrap().element_handle(id).unwrap()
        };
        assert_eq!(
            tooltips::hint(&mut app, entity, element).as_deref(),
            Some(words),
            "{id}"
        );
    }
    let track = thread
        .handle()
        .read()
        .snapshot
        .timeline_panel
        .as_ref()
        .unwrap()
        .tracks[0]
        .id
        .clone();
    let row = item_rect(
        &app,
        entity,
        "timeline-tracks",
        &track,
        "timeline-track-row",
    );
    let name = item_rect(
        &app,
        entity,
        "timeline-tracks",
        &track,
        "timeline-track-name",
    );
    assert_eq!(name.y, row.y, "the gutter's lines start at the row's top");
    asset_preview::show(&mut app, "timeline", "animation");
    scope_header(&app, entity, "animation");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

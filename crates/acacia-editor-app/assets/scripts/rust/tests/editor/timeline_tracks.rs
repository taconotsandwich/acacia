//! A track the timeline does not know by name, through the editor's own windows:
//! picked, added, edited in the inspector, scrubbed, undone, saved and reopened.

use super::*;
use acacia_editor::{
    presentation::inspector::InspectorRow,
    project::{
        TimelineClipContext, TimelineClipTable, TimelineTrackDescriptor, register_timeline_track,
    },
    session::EditorSession,
    state::{InspectorField, TimelinePanelView, TimelineSampleValue},
};
use std::{
    path::Path,
    sync::{Arc, Mutex},
};

const TRACK_TYPE: &str = "TestWindowCue";

/// Each local time and cue the track was asked to sample.
static SAMPLED: Mutex<Vec<(f32, String)>> = Mutex::new(Vec::new());

fn cue(clip: &TimelineClipTable) -> String {
    clip.get("cue")
        .and_then(|cue| cue.as_str())
        .unwrap_or_default()
        .to_string()
}

struct CueTrack;

impl TimelineTrackDescriptor for CueTrack {
    fn type_name(&self) -> &str {
        TRACK_TYPE
    }

    fn new_clip(&self, _context: &TimelineClipContext<'_>) -> Result<toml_edit::Table, String> {
        let mut payload = toml_edit::Table::new();
        payload["cue"] = toml_edit::value("hit");
        Ok(payload)
    }

    fn edit_clip(
        &self,
        clip: &mut toml_edit::Table,
        field: &str,
        value: &str,
    ) -> Result<(), String> {
        if field != "cue" {
            return Err(format!("no field '{field}'"));
        }
        clip["cue"] = toml_edit::value(value);
        Ok(())
    }

    fn clip_fields(&self, clip: &TimelineClipTable) -> Vec<InspectorField> {
        let mut row = InspectorField::new("", "Cue", cue(clip));
        row.editable = true;
        row.field_key = "cue".to_string();
        row.editor_kind = "text".to_string();
        vec![row]
    }

    fn sample_clip(&self, clip: &TimelineClipTable, local_time: f32) -> Option<String> {
        SAMPLED.lock().unwrap().push((local_time, cue(clip)));
        Some(cue(clip))
    }
}

/// A new project at `root` with the timeline package on and an empty timeline,
/// and the timeline's registry path.
fn create_project(root: &Path) -> String {
    EditorSession::create_project(root, None).unwrap();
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
    let (_, mut session) = acacia_editor_host::project_init::open_project(root).unwrap();
    let (created, path) = session.create_timeline("Shot", 8.0);
    assert!(created.is_success(), "{created:?}");
    path.unwrap()
}

/// The editor over live services on the project at `root`, showing the timeline.
fn open_editor(root: &Path, path: &str) -> (App, SessionThread, acacia_core::Entity) {
    let (_, mut session) = acacia_editor_host::project_init::open_project(root).unwrap();
    let id = session
        .snapshot()
        .assets
        .into_iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id;
    assert!(session.select_asset(&id).is_success());
    let (mut app, thread, entity) = service_fixture_with(session);
    asset_preview::show(&mut app, "assets", "timeline");
    run_until_idle(&mut app);
    (app, thread, entity)
}

fn panel(thread: &SessionThread) -> TimelinePanelView {
    thread
        .handle()
        .read()
        .snapshot
        .timeline_panel
        .clone()
        .unwrap()
}

fn click(app: &mut App, entity: acacia_core::Entity, id: &str) {
    let at = menus::point(app, entity, id, None);
    click_at(app, at);
}

fn menu_command(app: &mut App, entity: acacia_core::Entity, menu: &str, item: &str) {
    menus::open(app, entity, menu);
    let at = menus::point(app, entity, menu, Some(item));
    click_at(app, at);
}

fn text_of(app: &App, entity: acacia_core::Entity, id: &str) -> String {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    acacia_ui::presentation_text(document, document.element_handle(id).unwrap()).unwrap()
}

fn width_of(app: &App, entity: acacia_core::Entity, id: &str) -> f32 {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let element = document.element_handle(id).unwrap();
    acacia_ui::presentation_element_rect(&app.world, document, element)
        .unwrap()
        .width
        .get()
}

fn popup_is_open(app: &App, entity: acacia_core::Entity) -> bool {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let popup = document
        .element_handle("timeline-track-type-popup")
        .unwrap();
    document
        .view()
        .is_open_popup(document.resolve(popup).unwrap())
}

/// The center of the picker's option for `track_type`.
fn option_point(app: &App, entity: acacia_core::Entity, track_type: &str) -> [f32; 2] {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let item = document
        .collection_item_handle(
            document
                .element_handle("timeline-track-type-options")
                .unwrap(),
            &acacia_ui::UiSelectionKey::Text(track_type.into()),
            "timeline-track-type-option",
        )
        .unwrap();
    let rect = acacia_ui::presentation_element_rect(&app.world, document, item).unwrap();
    [
        rect.x + rect.width.get() / 2.0,
        rect.y + rect.height.get() / 2.0,
    ]
}

/// The label the lane shows on its first clip.
fn clip_label(app: &App, thread: &SessionThread, entity: acacia_core::Entity) -> String {
    let view = panel(thread);
    let clip = &view.clips[0];
    let key = format!("{}:{}{}", clip.track_id.len(), clip.track_id, clip.id);
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let body = document
        .collection_item_handle(
            document.element_handle("timeline-clips").unwrap(),
            &acacia_ui::UiSelectionKey::Text(key),
            "timeline-clip-body",
        )
        .unwrap();
    acacia_ui::presentation_text(document, body).unwrap()
}

fn inspector_row(thread: &SessionThread) -> (usize, InspectorRow) {
    let view = panel(thread);
    let clip = &view.clips[0];
    let key = format!("tracks[{}].clips[{}].cue", clip.track_id, clip.id);
    let rows = fields::panel(thread).rows;
    let index = rows
        .iter()
        .position(|row| row.field_key == key)
        .unwrap_or_else(|| panic!("no row {key}: {rows:?}"));
    (index, rows[index].clone())
}

/// Type `value` over the inspector row and commit it, as a person would.
fn edit_row(app: &mut App, thread: &SessionThread, entity: acacia_core::Entity, value: &str) {
    let (index, row) = inspector_row(thread);
    fields::scroll(app, entity, index as f32 * 26.0);
    let field = fields::element(app, entity, &row, "field-value");
    let at = {
        let store = app.world.resource::<UiDocumentStore>();
        let document = store.get(entity).unwrap();
        let rect = acacia_ui::presentation_element_rect(&app.world, document, field).unwrap();
        [
            rect.x + rect.width.get() / 2.0,
            rect.y + rect.height.get() / 2.0,
        ]
    };
    click_at(app, at);
    viewport::keys(app, &[("End", true), ("End", false)]);
    viewport::keys(
        app,
        &[
            ("LeftShift", true),
            ("Home", true),
            ("Home", false),
            ("LeftShift", false),
        ],
    );
    let frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.ingest(&acacia_window::WindowEvent {
        id: PRIMARY_WINDOW_ID,
        kind: acacia_window::WindowEventKind::Text(acacia_window::WindowTextEvent::Committed(
            value.into(),
        )),
    });
    app.update();
    app.world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .begin_frame();
    run_until_idle(app);
    viewport::keys(app, &[("Enter", true), ("Enter", false)]);
}

/// Where a press on the ruler lands on `time`.
fn ruler_point(app: &App, entity: acacia_core::Entity, time: f32) -> [f32; 2] {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    let ruler = document.element_handle("timeline-ruler").unwrap();
    let rect = acacia_ui::presentation_element_rect(&app.world, document, ruler).unwrap();
    let scale = (rect.width.get() - 196.0) / 8.0;
    [
        rect.x + 186.0 + time * scale,
        rect.y + rect.height.get() / 2.0,
    ]
}

#[test]
fn a_registered_track_goes_from_the_picker_to_a_reopened_project() {
    register_timeline_track(Arc::new(CueTrack)).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("timeline");
    let path = create_project(&root);
    let source = root.join(&path);
    let (mut app, thread, entity) = open_editor(&root, &path);

    // Transform tracks work as they did: the first type on offer is what `+ Track`
    // adds, and it turns no scrubbing on.
    assert_eq!(panel(&thread).track_types[0], "TransformPosition");
    assert_eq!(
        text_of(&app, entity, "timeline-track-type-value"),
        "TransformPosition"
    );
    click(&mut app, entity, "timeline-add-track");
    let view = panel(&thread);
    assert_eq!(view.tracks[0].type_name, "TransformPosition");
    assert!(!view.playback_enabled);
    let transform_only = std::fs::read(&source).unwrap();

    // The picker lists the transform tracks, then the registered type.
    click(&mut app, entity, "timeline-track-type");
    assert!(popup_is_open(&app, entity));
    assert_eq!(
        width_of(&app, entity, "timeline-track-type-popup"),
        width_of(&app, entity, "timeline-track-type")
    );
    for offered in &view.track_types {
        option_point(&app, entity, offered);
    }
    assert!(view.track_types.iter().any(|ty| ty == TRACK_TYPE));
    let at = option_point(&app, entity, TRACK_TYPE);
    click_at(&mut app, at);
    assert!(!popup_is_open(&app, entity));
    assert_eq!(
        text_of(&app, entity, "timeline-track-type-value"),
        TRACK_TYPE
    );
    assert_eq!(panel(&thread).tracks.len(), 1, "picking adds nothing");

    // The new track is created and selected, though the add turns scrubbing on.
    click(&mut app, entity, "timeline-add-track");
    let view = panel(&thread);
    let track = view.tracks[1].clone();
    assert_eq!(track.type_name, TRACK_TYPE);
    assert!(view.playback_enabled);
    assert_eq!(
        thread.handle().read().snapshot.timeline_selection.track,
        track.id
    );

    // `+ Clip` lands on it, and the lane shows the clip's payload.
    click(&mut app, entity, "timeline-add-clip");
    run_until_idle(&mut app);
    let view = panel(&thread);
    assert_eq!(view.clips[0].track_id, track.id);
    assert_eq!(clip_label(&app, &thread, entity), "hit");
    assert_eq!(inspector_row(&thread).1.value, "hit");
    let added = std::fs::read(&source).unwrap();

    // The inspector edits it through the descriptor.
    edit_row(&mut app, &thread, entity, "boom");
    assert_eq!(inspector_row(&thread).1.value, "boom");
    assert_eq!(clip_label(&app, &thread, entity), "boom");
    let edited = std::fs::read(&source).unwrap();
    assert_ne!(edited, added);

    // Take focus from the field, whose menu offers no Undo of the project's.
    click(&mut app, entity, "timeline-panel");

    // Scrubbing the ruler samples through the descriptor and writes nothing.
    SAMPLED.lock().unwrap().clear();
    let press = ruler_point(&app, entity, 0.5);
    pointer_frame(&mut app, press, true);
    run_until_idle(&mut app);
    let playhead = thread.handle().read().snapshot.timeline_selection.playhead;
    assert!((playhead - 0.5).abs() < 0.01, "{playhead}");
    let drag = ruler_point(&app, entity, 0.75);
    pointer_frame(&mut app, drag, true);
    run_until_idle(&mut app);
    let scrubbed = thread.handle().read().snapshot.timeline_selection.playhead;
    assert!((scrubbed - 0.75).abs() < 0.01, "{scrubbed}");
    {
        let sampled = SAMPLED.lock().unwrap();
        for time in [playhead, scrubbed] {
            assert!(
                sampled
                    .iter()
                    .any(|(local, cue)| (local - time).abs() < 0.001 && cue == "boom"),
                "{time} not in {sampled:?}"
            );
        }
    }
    pointer_frame(&mut app, drag, false);
    run_until_idle(&mut app);
    let samples = thread
        .handle()
        .with_session(move |session| session.sample_selected_timeline(scrubbed))
        .unwrap();
    assert!(
        matches!(
            samples.as_slice(),
            [edit] if matches!(
                &edit.value,
                TimelineSampleValue::Track { type_name, value, .. }
                    if type_name == TRACK_TYPE && value == "boom"
            )
        ),
        "{samples:?}"
    );
    assert_eq!(std::fs::read(&source).unwrap(), edited);

    // Undo and redo take the edit back and forth through the Edit menu.
    menu_command(&mut app, entity, "menu-edit", "undo");
    assert_eq!(std::fs::read(&source).unwrap(), added);
    assert_eq!(inspector_row(&thread).1.value, "hit");
    assert_eq!(clip_label(&app, &thread, entity), "hit");
    menu_command(&mut app, entity, "menu-edit", "redo");
    assert_eq!(std::fs::read(&source).unwrap(), edited);
    assert_eq!(inspector_row(&thread).1.value, "boom");
    assert_eq!(clip_label(&app, &thread, entity), "boom");

    // Further back, the clip and the track go too, and scrubbing with them.
    for _ in 0..3 {
        menu_command(&mut app, entity, "menu-edit", "undo");
    }
    assert_eq!(std::fs::read(&source).unwrap(), transform_only);
    let view = panel(&thread);
    assert_eq!(view.tracks.len(), 1);
    assert!(!view.playback_enabled);
    for _ in 0..3 {
        menu_command(&mut app, entity, "menu-edit", "redo");
    }
    assert_eq!(std::fs::read(&source).unwrap(), edited);
    assert!(panel(&thread).playback_enabled);

    // Saving through the File menu leaves the document as edited, and reopening
    // reads all of it back.
    menu_command(&mut app, entity, "menu-file", "save");
    let toasts = notifications::toasts(&app, entity);
    assert!(
        toasts
            .iter()
            .any(|(message, error, _)| message == "World saved" && !error),
        "{toasts:?}"
    );
    assert_eq!(std::fs::read(&source).unwrap(), edited);
    app.shutdown().unwrap();
    thread.stop().unwrap();

    let (mut app, thread, entity) = open_editor(&root, &path);
    run_until_idle(&mut app);
    let view = panel(&thread);
    assert_eq!(view.tracks[1].id, track.id);
    assert_eq!(view.tracks[1].type_name, TRACK_TYPE);
    assert!(view.playback_enabled);
    assert_eq!(clip_label(&app, &thread, entity), "boom");
    assert_eq!(inspector_row(&thread).1.value, "boom");
    assert_eq!(std::fs::read(&source).unwrap(), edited);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

use super::*;
use acacia_animation3d_editor::{
    motion_database_authoring::{MotionDatabaseDocument, MotionDatabaseEditorSnapshot},
    retarget_authoring::{AnimationClip3D, RetargetMap, Skeleton},
    session::RetargetEditing,
};
use acacia_core::{Asset, AssetId};
use acacia_editor::session::EditorSession;
use acacia_ui_api::UiElementId;
use acacia_ui_script::UiPresentationCommands;

use super::skeletal_clip::rig;

const BONES: &str = "motion-database-bones";
const TRAJECTORY: &str = "motion-database-trajectory";
const CLIPS: &str = "motion-database-clips";
const CANDIDATES: &str = "motion-database-candidates";

/// The editor showing the Animation panel, over a project holding two imported
/// rigs, `rig` listed first so a new database starts from its clip. Everything
/// here goes through the pointer and the keyboard; only the panel's scroll
/// offset is set directly.
struct Panel {
    temp: tempfile::TempDir,
    app: App,
    thread: SessionThread,
    entity: acacia_core::Entity,
}

impl Panel {
    fn new() -> Self {
        crate::initialize_editor_registry();
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("project");
        let thread = SessionThread::spawn(move || {
            EditorSession::create_project(&root, None).unwrap();
            let path = root.join("acacia.toml");
            let mut manifest = std::fs::read_to_string(&path)
                .unwrap()
                .parse::<toml_edit::DocumentMut>()
                .unwrap();
            for package in ["acacia-animation3d", "acacia-import-gltf"] {
                manifest["engine"]["packages"]["enabled"]
                    .as_array_mut()
                    .unwrap()
                    .push(package);
            }
            std::fs::write(path, manifest.to_string()).unwrap();
            let (_, mut session) = acacia_editor_host::project_init::open_project(&root).unwrap();
            for (name, rest_y) in [("rig", 1.0), ("second", 2.0)] {
                rig::write_rig(&root.join("assets"), name, rest_y);
                let file = format!("assets/{name}.gltf");
                let registered = session.register_asset(&file);
                assert!(registered.is_success(), "{registered:?}");
                let imported = session.import_asset(&file);
                assert!(imported.is_success(), "{imported:?}");
            }
            session
        })
        .unwrap();
        let (mut app, thread, entity) = fixture_from(thread);
        asset_preview::show(&mut app, "assets", "animation");
        run_until_idle(&mut app);
        Self {
            temp,
            app,
            thread,
            entity,
        }
    }

    fn view(&self) -> MotionDatabaseEditorSnapshot {
        self.thread
            .handle()
            .read()
            .snapshot
            .extensions
            .get::<MotionDatabaseEditorSnapshot>()
            .cloned()
            .unwrap()
    }

    fn source(&self) -> std::path::PathBuf {
        self.temp
            .path()
            .join("project")
            .join(self.view().source_path)
    }

    /// What the source on disk says.
    fn saved(&self) -> MotionDatabaseDocument {
        MotionDatabaseDocument::parse(&std::fs::read(self.source()).unwrap()).unwrap()
    }

    /// The asset of a kind imported from one of the rigs.
    fn asset(&self, kind: &str, file: &str) -> AssetId {
        let snapshot = self.thread.handle().read().snapshot;
        let asset = snapshot
            .assets
            .iter()
            .find(|asset| asset.kind == kind && asset.path.contains(file))
            .unwrap_or_else(|| panic!("no {kind} in {file}"));
        asset.id.parse().unwrap()
    }

    fn element(&self, id: &str) -> UiElementId {
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(self.entity).unwrap();
        document
            .element_handle(id)
            .unwrap_or_else(|| panic!("no element {id}"))
    }

    fn row(&self, collection: &str, key: &str, id: &str) -> UiElementId {
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(self.entity).unwrap();
        document
            .collection_item_handle(
                document.element_handle(collection).unwrap(),
                &acacia_ui_mount::UiSelectionKey::Text(key.into()),
                id,
            )
            .unwrap_or_else(|| panic!("no element {id} in row {key} of {collection}"))
    }

    fn text_of(&self, element: UiElementId) -> String {
        let store = self.app.world.resource::<UiDocumentStore>();
        acacia_ui_mount::presentation_text(store.get(self.entity).unwrap(), element).unwrap()
    }

    fn text(&self, id: &str) -> String {
        self.text_of(self.element(id))
    }

    fn row_text(&self, collection: &str, key: &str, id: &str) -> String {
        self.text_of(self.row(collection, key, id))
    }

    /// The panel scrolled to show `element`, and where the middle of it is then.
    fn reveal(&mut self, element: UiElementId) -> [f32; 2] {
        let panel = self.element("motion-database-panel");
        self.scroll(panel, 0.0);
        let offset = self.rect(element).y - self.rect(panel).y - 8.0;
        self.scroll(panel, offset.max(0.0));
        let rect = self.rect(element);
        [
            rect.x + rect.width.get() / 2.0,
            rect.y + rect.height.get() / 2.0,
        ]
    }

    fn scroll(&mut self, panel: UiElementId, offset: f32) {
        self.app
            .world
            .resource_mut::<UiPresentationCommands>()
            .set_scroll_offset(panel, [0.0, offset]);
        run_until_idle(&mut self.app);
    }

    fn rect(&self, element: UiElementId) -> acacia_ui_api::UiElementRect {
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(self.entity).unwrap();
        acacia_ui_mount::presentation_element_rect(&self.app.world, document, element).unwrap()
    }

    fn click(&mut self, element: UiElementId) {
        let point = self.reveal(element);
        click_at(&mut self.app, point);
    }

    fn press(&mut self, id: &str) {
        self.click(self.element(id));
    }

    fn press_row(&mut self, collection: &str, key: &str, id: &str) {
        self.click(self.row(collection, key, id));
    }

    /// Clicks into the field, replaces what it holds and presses Enter.
    fn fill_element(&mut self, element: UiElementId, value: &str) {
        self.click(element);
        viewport::keys(&mut self.app, &[("End", true), ("End", false)]);
        viewport::keys(
            &mut self.app,
            &[
                ("ShiftLeft", true),
                ("Home", true),
                ("Home", false),
                ("ShiftLeft", false),
            ],
        );
        let frames = self
            .app
            .world
            .resource_mut::<acacia_window::WindowInputFrames>();
        frames.begin_frame();
        frames.ingest(&acacia_window::WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: acacia_window::WindowEventKind::Text(acacia_window::WindowTextEvent::Committed(
                value.into(),
            )),
        });
        self.app.update();
        self.app
            .world
            .resource_mut::<acacia_window::WindowInputFrames>()
            .begin_frame();
        run_until_idle(&mut self.app);
        viewport::keys(&mut self.app, &[("Enter", true), ("Enter", false)]);
        run_until_idle(&mut self.app);
    }

    fn fill(&mut self, id: &str, value: &str) {
        self.fill_element(self.element(id), value);
    }

    fn fill_row(&mut self, collection: &str, key: &str, id: &str, value: &str) {
        self.fill_element(self.row(collection, key, id), value);
    }

    /// Choose a row of the open picker.
    fn choose(&mut self, value: &str) {
        let option = self.row("field-options", &format!("value\n{value}"), "field-option");
        let rect = self.rect(option);
        click_at(
            &mut self.app,
            [
                rect.x + rect.width.get() / 2.0,
                rect.y + rect.height.get() / 2.0,
            ],
        );
        run_until_idle(&mut self.app);
    }

    fn create(&mut self, name: &str) {
        self.press("animation-new");
        self.fill("motion-database-create-name", name);
        self.press("motion-database-create");
        assert!(
            self.thread
                .handle()
                .read()
                .snapshot
                .extensions
                .get::<MotionDatabaseEditorSnapshot>()
                .is_some()
        );
    }

    fn visible(&self, id: &str) -> bool {
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(self.entity).unwrap();
        acacia_ui_mount::presentation_element_rect(&self.app.world, document, self.element(id))
            .is_ok_and(|rect| rect.height.get() > 0.0)
    }
}

#[test]
fn a_database_is_authored_in_the_panel_and_saved_only_by_apply() {
    let mut panel = Panel::new();
    panel.create("Walks");
    let source = panel.source();
    let rig_skeleton = panel.asset(Skeleton::TYPE_NAME, "rig.gltf");
    let rig_clip = panel.asset(AnimationClip3D::TYPE_NAME, "rig.gltf");
    assert!(
        panel
            .text("motion-database-name")
            .ends_with("Walks.acaciadata")
    );
    assert!(panel.text("motion-database-skeleton").contains("rig.gltf"));
    assert!(
        panel
            .row_text(CLIPS, "0", "motion-database-clip")
            .contains("rig.gltf")
    );
    assert_eq!(
        panel.row_text(CLIPS, "0", "motion-database-map"),
        "No retarget map"
    );
    assert_eq!(panel.text("motion-database-sample-rate"), "30");
    let saved = std::fs::read(&source).unwrap();

    // A field only visited edits nothing.
    panel.press("motion-database-sample-rate");
    panel.press("motion-database-weight-pose-positions");
    assert!(!panel.view().dirty);
    assert!(!panel.view().can_undo);

    panel.fill("motion-database-sample-rate", "20");
    panel.fill("motion-database-weight-pose-positions", "2");
    panel.fill("motion-database-weight-pose-velocities", "0.5");
    panel.fill("motion-database-weight-trajectory-positions", "3");
    panel.fill("motion-database-weight-trajectory-facings", "0.25");
    panel.press("motion-database-add-bone");
    panel.choose("root");
    panel.press("motion-database-add-bone");
    panel.choose("joint");
    panel.press_row(BONES, "0", "motion-database-bone-remove");
    assert_eq!(panel.row_text(BONES, "0", "motion-database-bone"), "joint");
    panel.press_row(BONES, "0", "motion-database-bone");
    panel.choose("root");
    assert_eq!(panel.row_text(BONES, "0", "motion-database-bone"), "root");
    panel.press_row(BONES, "0", "motion-database-bone");
    panel.choose("joint");
    panel.fill_row(TRAJECTORY, "0", "motion-database-trajectory-time", "0.1");
    panel.press_row(TRAJECTORY, "2", "motion-database-trajectory-remove");
    panel.press("motion-database-add-time");
    assert_eq!(
        panel.row_text(TRAJECTORY, "2", "motion-database-trajectory-time"),
        "0.6"
    );

    let config = panel.view().source.config;
    assert_eq!(config.sample_rate, 20.0);
    assert_eq!(config.weights.pose_positions, 2.0);
    assert_eq!(config.weights.pose_velocities, 0.5);
    assert_eq!(config.weights.trajectory_positions, 3.0);
    assert_eq!(config.weights.trajectory_facings, 0.25);
    assert_eq!(config.pose_bones, ["joint"]);
    assert_eq!(config.trajectory_times, [0.1, 0.4, 0.6]);
    assert!(panel.view().dirty);
    assert_eq!(std::fs::read(&source).unwrap(), saved);
    assert_eq!(panel.view().source.skeleton, rig_skeleton);
    assert_eq!(panel.view().source.clips[0].clip_id, rig_clip);

    panel.press("motion-database-undo");
    assert_eq!(panel.view().source.config.trajectory_times, [0.1, 0.4]);
    panel.press("motion-database-redo");
    assert_eq!(panel.view().source.config.trajectory_times, [0.1, 0.4, 0.6]);

    panel.press("motion-database-apply");
    assert!(!panel.view().dirty);
    assert_eq!(panel.saved().source(), &panel.view().source);
    assert_eq!(
        panel.text("motion-database-status"),
        "The database bakes as authored."
    );

    panel.fill("motion-database-sample-rate", "10");
    panel.press("motion-database-discard");
    assert_eq!(panel.view().source.config.sample_rate, 20.0);
    // A field keeps what was typed into it until focus leaves.
    panel.press("motion-database-weight-pose-positions");
    assert_eq!(panel.text("motion-database-sample-rate"), "20");

    panel.press("motion-database-close");
    assert!(
        panel
            .thread
            .handle()
            .read()
            .snapshot
            .extensions
            .get::<MotionDatabaseEditorSnapshot>()
            .is_none()
    );
}

#[test]
fn a_problem_shows_where_it_belongs_and_keeps_apply_from_saving() {
    let mut panel = Panel::new();
    panel.create("Walks");
    let saved = std::fs::read(panel.source()).unwrap();

    panel.fill("motion-database-sample-rate", "0");

    let issue = panel.text("motion-database-config-issue");
    assert!(issue.contains("sample rate"), "{issue}");
    assert_eq!(panel.text("motion-database-preview-status"), issue);
    assert_eq!(
        panel.text("motion-database-status"),
        "This draft cannot bake. Its problems are shown where they belong."
    );
    assert_eq!(
        panel.text("motion-database-query"),
        "No search has run yet."
    );
    panel.press("motion-database-apply");
    assert_eq!(std::fs::read(panel.source()).unwrap(), saved);
    panel.fill("motion-database-sample-rate", "30");
    assert_eq!(panel.text("motion-database-config-issue"), "");

    panel.fill("motion-database-sample-rate", "not a number");
    assert_eq!(panel.view().source.config.sample_rate, 30.0);
}

#[test]
fn a_clip_for_another_rig_asks_for_a_map_in_its_row() {
    let mut panel = Panel::new();
    let rig_skeleton = panel.asset(Skeleton::TYPE_NAME, "rig.gltf");
    let other_skeleton = panel.asset(Skeleton::TYPE_NAME, "second.gltf");
    let other_clip = panel.asset(AnimationClip3D::TYPE_NAME, "second.gltf");
    let closed = panel
        .thread
        .handle()
        .command(move |session| {
            let created = session.create_retarget_map("Walk", other_skeleton, rig_skeleton);
            assert!(created.is_success(), "{created:?}");
            session.close_retarget_map(false)
        })
        .unwrap();
    assert!(closed.is_success(), "{closed:?}");
    run_until_idle(&mut panel.app);
    let map = panel.asset(RetargetMap::TYPE_NAME, "Walk");
    panel.create("Walks");

    panel.press("motion-database-add-clip");
    panel.choose(&other_clip.to_string());

    assert_eq!(panel.view().source.clips[1].clip_id, other_clip);
    let issue = panel.row_text(CLIPS, "1", "motion-database-clip-issue");
    assert!(!issue.is_empty());
    assert_eq!(panel.row_text(CLIPS, "0", "motion-database-clip-issue"), "");
    assert_eq!(panel.text("motion-database-preview-status"), issue);

    panel.press_row(CLIPS, "1", "motion-database-map");
    panel.choose(&map.to_string());

    assert_eq!(panel.row_text(CLIPS, "1", "motion-database-clip-issue"), "");
    assert!(
        panel
            .row_text(CLIPS, "1", "motion-database-map")
            .starts_with("Retarget: ")
    );
    assert_eq!(panel.view().diagnostics, Vec::new());

    panel.press_row(CLIPS, "1", "motion-database-map");
    panel.choose("");
    assert_eq!(
        panel.row_text(CLIPS, "1", "motion-database-map"),
        "No retarget map"
    );

    panel.press_row(CLIPS, "1", "motion-database-clip");
    panel.choose(
        &panel
            .asset(AnimationClip3D::TYPE_NAME, "rig.gltf")
            .to_string(),
    );
    assert_eq!(panel.view().diagnostics, Vec::new());

    panel.press_row(CLIPS, "1", "motion-database-clip-remove");
    assert_eq!(panel.view().source.clips.len(), 1);
}

#[test]
fn the_skeleton_field_lists_skeletons_and_says_what_a_change_leaves_behind() {
    let mut panel = Panel::new();
    panel.create("Walks");
    let other = panel.asset(Skeleton::TYPE_NAME, "second.gltf");

    panel.press("motion-database-skeleton");
    panel.choose(&other.to_string());

    assert_eq!(panel.view().source.skeleton, other);
    assert!(
        !panel
            .row_text(CLIPS, "0", "motion-database-clip-issue")
            .is_empty()
    );
}

#[test]
fn the_search_is_tried_and_inspected_in_the_panel_without_being_saved() {
    let mut panel = Panel::new();
    panel.create("Walks");
    panel.press("motion-database-add-bone");
    panel.choose("joint");
    panel.press("motion-database-apply");
    let saved = std::fs::read(panel.source()).unwrap();
    let default_rate = panel.text("motion-database-search-query-rate");
    assert_eq!(default_rate, "1");

    panel.fill("motion-database-time", "0.5");
    assert_eq!(panel.text("motion-database-time"), "0.5");
    assert!(
        panel
            .text("motion-database-playback")
            .starts_with("Playing ")
    );
    let first = panel.row_text(CANDIDATES, "0", "motion-database-candidate");
    assert!(first.starts_with("Frame "), "{first}");
    assert!(first.contains("Cost "), "{first}");
    assert!(
        panel
            .text("motion-database-query")
            .starts_with("Searched 0.000 s ago")
    );

    panel.fill("motion-database-search-query-rate", "30");
    let query = panel.text("motion-database-query");
    assert!(!query.starts_with("Searched 0.000 s ago"), "{query}");

    for (id, value) in [
        ("motion-database-search-pose-weight", "0"),
        ("motion-database-search-trajectory-weight", "2"),
        ("motion-database-search-threshold", "0.5"),
        ("motion-database-search-inertialize", "0.25"),
        ("motion-database-search-half-life", "0.5"),
        ("motion-database-search-velocity-x", "1"),
        ("motion-database-search-velocity-z", "2"),
        ("motion-database-search-facing-x", "1"),
        ("motion-database-search-facing-z", "0"),
    ] {
        panel.fill(id, value);
        assert_eq!(panel.text(id), value);
    }
    let settings = panel.view().settings;
    assert_eq!(settings.pose_weight, 0.0);
    assert_eq!(settings.trajectory_weight, 2.0);
    assert_eq!(settings.query_rate, 30);
    assert_eq!(settings.change_threshold, 0.5);
    assert_eq!(settings.inertialize_duration, 0.25);
    assert_eq!(settings.steering_half_life, 0.5);
    assert_eq!(settings.desired_velocity, [1.0, 2.0]);
    assert_eq!(settings.desired_facing, [1.0, 0.0]);

    // What cannot run is refused, and the field shows what still applies once
    // it gives up focus.
    panel.fill("motion-database-search-query-rate", "0");
    assert_eq!(panel.view().settings.query_rate, 30);
    panel.press("motion-database-search-threshold");
    assert_eq!(panel.text("motion-database-search-query-rate"), "30");

    assert!(!panel.view().dirty);
    assert_eq!(std::fs::read(panel.source()).unwrap(), saved);
}

#[test]
fn an_authored_database_opens_from_its_selection() {
    let mut panel = Panel::new();
    panel.create("Walks");
    panel.press("motion-database-close");
    assert!(panel.visible("motion-database-load"));

    panel.press("motion-database-load");

    assert!(
        panel
            .text("motion-database-name")
            .ends_with("Walks.acaciadata")
    );
}

//! The skeletal clip workflow, driven through the panels an animator uses:
//! Animation and its clip picker, Asset Structure, the asset preview and the
//! inspector's reimport button.

use super::*;
use acacia_animation3d_editor::clip_preview::ClipPreviewSnapshot;
use acacia_editor::{
    dock::controller::DockState,
    session::{EditorJobSnapshot, EditorJobStatus, EditorSession},
};
use acacia_editor_host::thumbnails::ThumbnailCache;
use std::time::{Duration, Instant};

#[path = "skeletal_clip/authored.rs"]
mod authored;
#[path = "skeletal_clip/retarget.rs"]
mod retarget;
#[path = "../../../src/tests/project/retarget/transaction/fixture.rs"]
pub(super) mod rig;
#[path = "skeletal_clip/source.rs"]
mod source;

const CLIP: &str = "acacia.animation3d.animationclip3d";
const SKELETON: &str = "acacia.animation3d.skeleton";

struct SkeletalClipFixture {
    app: App,
    thread: SessionThread,
    entity: acacia_core::Entity,
    temp: tempfile::TempDir,
}

impl SkeletalClipFixture {
    /// A project holding one imported glTF rig per name.
    fn new(rigs: &'static [(&'static str, f32)]) -> Self {
        crate::initialize_editor_registry();
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("clips");
        EditorSession::create_project(&root, None).unwrap();
        let path = root.join("clips.acaprj");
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
        for (name, rest_y) in rigs {
            rig::write_rig(&root.join("assets"), name, *rest_y);
            let imported = session.import_asset(&format!("assets/{name}.gltf"));
            assert!(imported.is_success(), "{imported:?}");
        }
        let (app, thread, entity) = fixture_from(service_thread(session, DockState::new()));
        Self {
            temp,
            app,
            thread,
            entity,
        }
    }

    fn root(&self) -> std::path::PathBuf {
        self.temp.path().join("clips")
    }

    /// The id of the asset of `kind` that came from the source named `name`.
    fn asset(&self, kind: &str, name: &str) -> String {
        self.thread
            .handle()
            .read()
            .snapshot
            .assets
            .iter()
            .find(|asset| asset.kind == kind && asset.path.contains(&format!("/{name}.")))
            .unwrap()
            .id
            .clone()
    }

    /// Bring up the panels that inspect a clip, then choose it from the
    /// Animation panel's picker: a glTF's clip has no asset browser row.
    fn open_clip(&mut self, clip: &str) {
        asset_preview::show(&mut self.app, "assets", "animation");
        asset_preview::show(&mut self.app, "world-hierarchy", "asset-structure");
        asset_preview::show(&mut self.app, "viewport", "asset-preview");
        self.click("animation-clip-choice");
        self.click_item("field-options", &format!("value\n{clip}"), "field-option");
        run_until_idle(&mut self.app);
    }

    fn preview(&self) -> ClipPreviewSnapshot {
        self.thread
            .handle()
            .read()
            .snapshot
            .extensions
            .get::<ClipPreviewSnapshot>()
            .cloned()
            .unwrap()
    }

    fn text(&self, id: &str) -> String {
        animation::text_value(&self.app, self.entity, id)
    }

    fn output(&self, row: &str) -> Option<String> {
        let store = self.app.world.resource::<UIDocumentStore>();
        let document = store.get(self.entity).unwrap();
        let value = document.collection_item_handle(
            &self.app.world,
            document.element_handle(&self.app.world, "animation-outputs").unwrap(),
            &acacia_ui_mount::UISelectionKey::Text(row.into()),
            "animation-output-value",
        )?;
        acacia_ui_mount::presentation_text(&self.app.world, document, value).ok()
    }

    fn lanes(&self) -> Vec<String> {
        let snapshot = self.thread.handle().read().snapshot;
        let panel = snapshot.animation_panel.as_ref().unwrap();
        panel.lanes.iter().map(|lane| lane.id.clone()).collect()
    }

    fn click(&mut self, id: &str) {
        let point = menus::point(&self.app, self.entity, id, None);
        click_at(&mut self.app, point);
    }

    /// A click that leaves the frame loop running, for a clip that is playing.
    fn click_while_playing(&mut self, id: &str) {
        let point = menus::point(&self.app, self.entity, id, None);
        pointer_frame(&mut self.app, point, true);
        pointer_frame(&mut self.app, point, false);
    }

    fn click_item(&mut self, view: &str, key: &str, local: &str) {
        let point = {
            let store = self.app.world.resource::<UIDocumentStore>();
            let document = store.get(self.entity).unwrap();
            let item = document
                .collection_item_handle(
                    &self.app.world,
                    document.element_handle(&self.app.world, view).unwrap(),
                    &acacia_ui_mount::UISelectionKey::Text(key.into()),
                    local,
                )
                .unwrap();
            let rect = acacia_ui_mount::presentation_element_rect(&self.app.world, document, item).unwrap();
            [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0]
        };
        click_at(&mut self.app, point);
    }

    fn click_structure_row(&mut self, row: &str) {
        self.click_item("asset-structure", row, "structure-row");
    }

    /// Press the playhead ruler at `fraction` of the clip and let go.
    fn scrub(&mut self, fraction: f32) {
        let point = {
            let store = self.app.world.resource::<UIDocumentStore>();
            let document = store.get(self.entity).unwrap();
            let rect = acacia_ui_mount::presentation_element_rect(
                &self.app.world,
                document,
                document.element_handle(&self.app.world, "animation-scrub").unwrap(),
            )
            .unwrap();
            [rect.x + rect.width.get() * fraction, rect.y + 16.0]
        };
        pointer_frame(&mut self.app, point, true);
        pointer_frame(&mut self.app, point, false);
        run_until_idle(&mut self.app);
    }

    /// Where a press lands on the lowest notification, while one is showing.
    fn notification(&self) -> Option<[f32; 2]> {
        let store = self.app.world.resource::<UIDocumentStore>();
        let document = store.get(self.entity).unwrap();
        let rect = acacia_ui_mount::presentation_element_rect(
            &self.app.world,
            document,
            document.element_handle(&self.app.world, "notifications").unwrap(),
        )
        .unwrap();
        (rect.height.get() > 0.0).then(|| [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() - 16.0])
    }

    /// Press the notifications away: they sit over the end of the inspector's list.
    fn dismiss_notifications(&mut self) {
        while let Some(point) = self.notification() {
            pointer_frame(&mut self.app, point, true);
            pointer_frame(&mut self.app, point, false);
            pointer_frame(&mut self.app, [0.0, 0.0], false);
            run_until_idle(&mut self.app);
        }
    }

    /// Press the inspector's reimport button, at the end of its list, and move
    /// the pointer off it: a hovered button at the bottom of the scrolled list
    /// flips the list's scroll extents every frame. Returns once the import it
    /// asked for has ended; the asset watcher may still import the same source.
    fn reimport_from_inspector(&mut self) {
        self.dismiss_notifications();
        let last_job = |session: &mut EditorSession| session.jobs().last().map(|job| job.id);
        let seen = self.thread.handle().with_session(last_job).unwrap();
        let rows = fields::panel(&self.thread).rows;
        fields::scroll(&mut self.app, self.entity, rows.len() as f32 * 34.0);
        let actions = rows.iter().find(|row| row.editor_kind == "inspector-actions").unwrap();
        let button = fields::element(&self.app, self.entity, actions, "inspector-reimport-asset");
        let point = hierarchy::center(&self.app, self.entity, button);
        pointer_frame(&mut self.app, point, true);
        pointer_frame(&mut self.app, point, false);
        pointer_frame(&mut self.app, [0.0, 0.0], false);
        self.run_background_while(move |session| {
            let asked = session.jobs_after(seen);
            importing(asked.first().expect("the button started no import"))
        });
        run_until_idle(&mut self.app);
    }

    /// Run the session's background work for as long as `busy` holds.
    fn run_background_while(&self, busy: impl Fn(&EditorSession) -> bool + Copy + Send + 'static) {
        let deadline = Instant::now() + Duration::from_secs(60);
        let tick = move |services: &std::rc::Rc<acacia_editor_host::editor_services::EditorServices>| {
            let mut session = services.session().borrow_mut();
            if !busy(&session) {
                return false;
            }
            let thumbnails = ThumbnailCache::<()>::new(|_| ());
            let background = services.background();
            background.tick(&mut session, services.render(), &thumbnails, Instant::now());
            true
        };
        while self.thread.handle().with_services(tick).unwrap() {
            assert!(Instant::now() < deadline, "the import never ended");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Rewrite the rig's glTF source through `edit`, once no import reads it.
    fn edit_rig(&self, name: &str, edit: impl FnOnce(&mut serde_json::Value)) {
        self.run_background_while(|session| session.jobs().iter().any(importing));
        let path = self.root().join(format!("assets/{name}.gltf"));
        let mut gltf: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        edit(&mut gltf);
        std::fs::write(path, serde_json::to_vec_pretty(&gltf).unwrap()).unwrap();
    }

    fn finish(mut self) {
        self.app.shutdown().unwrap();
        self.thread.stop().unwrap();
    }
}

fn importing(job: &EditorJobSnapshot) -> bool {
    matches!(job.status, EditorJobStatus::Queued | EditorJobStatus::Running)
}

fn joint_height(preview: &ClipPreviewSnapshot) -> f32 {
    let pose = preview.frame.pose.as_ref().unwrap();
    pose.bones[1].local.translation.y
}

#[test]
fn the_shortest_animation_panel_keeps_a_lane_beside_the_clip_outputs() {
    let mut fixture = SkeletalClipFixture::new(&[("hero", 1.0)]);
    let clip = fixture.asset(CLIP, "hero");
    fixture.open_clip(&clip);
    let store = fixture.app.world.resource::<UIDocumentStore>();
    let document = store.get(fixture.entity).unwrap();
    let rect = |id: &str| {
        let element = document.element_handle(&fixture.app.world, id).unwrap();
        acacia_ui_mount::presentation_element_rect(&fixture.app.world, document, element).unwrap()
    };
    let bottom = |id: &str| rect(id).y + rect(id).height.get();
    let panel = bottom("animation-panel");
    assert!(rect("animation-lanes").height.get() >= acacia_editor_theme::LANE_HEIGHT);
    assert!(rect("animation-outputs").height.get() > 0.0);
    assert!(bottom("animation-outputs") <= panel);

    // The transport shares the toolbar row, and the row still fits.
    let right = |id: &str| rect(id).x + rect(id).width.get();
    let toolbar = rect("animation-new").y;
    for id in ["animation-play", "animation-preview-skeleton", "animation-sample-rate"] {
        assert_eq!(rect(id).y, toolbar, "{id}");
        assert!(right(id) <= right("animation-panel"), "{id} leaves the panel");
    }
}

#[test]
fn the_transport_runs_an_explicit_clock_that_stops_with_its_panel() {
    let mut fixture = SkeletalClipFixture::new(&[("hero", 1.0)]);
    let clip = fixture.asset(CLIP, "hero");
    fixture.open_clip(&clip);
    assert_eq!(fixture.text("animation-play"), "Play");

    fixture.click("animation-play");
    assert!(fixture.preview().playing);
    assert_eq!(fixture.text("animation-play"), "Pause");
    for _ in 0..12 {
        host_frame(&mut fixture.app);
    }
    let running = fixture.preview().frame.time;
    assert!(running > 0.05 && running < 1.0, "{running}");
    assert!(
        (joint_height(&fixture.preview()) - (1.0 + running)).abs() < 0.02,
        "the pose follows the clock"
    );

    // Pause holds the pose where it is.
    fixture.click_while_playing("animation-play");
    run_until_idle(&mut fixture.app);
    assert!(!fixture.preview().playing);
    let paused = fixture.preview().frame.time;
    assert_eq!(fixture.text("animation-play"), "Play");
    wait(&mut fixture.app, 0.2);
    assert_eq!(fixture.preview().frame.time, paused);

    // Stop returns to the start.
    fixture.click("animation-stop");
    assert_eq!(fixture.preview().frame.time, 0.0);
    assert_eq!(fixture.text("animation-preview-time"), "0.000 / 1.000 s");

    // Scrubbing takes over from a running clock.
    fixture.click("animation-play");
    host_frame(&mut fixture.app);
    host_frame(&mut fixture.app);
    fixture.scrub(0.5);
    assert!(!fixture.preview().playing);
    assert!((fixture.preview().frame.time - 0.5).abs() < 0.01);

    // Nothing plays behind a hidden panel.
    fixture.click("animation-play");
    host_frame(&mut fixture.app);
    asset_preview::show(&mut fixture.app, "animation", "assets");
    assert!(!fixture.preview().playing);
    fixture.finish();
}

#[test]
fn reimporting_keeps_the_preview_and_rebinds_or_clears_the_selected_bone() {
    let mut fixture = SkeletalClipFixture::new(&[("hero", 1.0)]);
    let clip = fixture.asset(CLIP, "hero");
    fixture.open_clip(&clip);
    fixture.click_structure_row("bone:1");
    fixture.scrub(0.5);
    let owners = fixture
        .thread
        .handle()
        .with_session(|session| session.preview_owners())
        .unwrap();
    assert_eq!(fixture.output("bone").unwrap(), "root / joint");

    // A new joint ahead of the selected one moves it along the skeleton.
    fixture.edit_rig("hero", |gltf| {
        let nodes = gltf["nodes"].as_array_mut().unwrap();
        nodes.push(serde_json::json!({"name": "hip"}));
        gltf["nodes"][1]["children"] = serde_json::json!([3, 2]);
        gltf["skins"][0]["joints"] = serde_json::json!([1, 3, 2]);
        let skin = gltf["skins"][0].as_object_mut().unwrap();
        skin.remove("inverseBindMatrices");
    });
    fixture.reimport_from_inspector();
    let same_owners = fixture
        .thread
        .handle()
        .with_session(|session| session.preview_owners())
        .unwrap();
    assert_eq!(same_owners, owners, "the document keeps its identity");
    let snapshot = fixture.thread.handle().read().snapshot;
    let element = snapshot.presentation.structure_selection.element_id.clone();
    assert_ne!(element, "bone:1");
    assert_eq!(fixture.output("bone").unwrap(), "root / joint");
    assert!((fixture.preview().frame.time - 0.5).abs() < 0.01);
    assert_eq!(fixture.output("notice-0"), None);

    // A joint that is gone clears the selection, and says so.
    fixture.edit_rig("hero", |gltf| {
        gltf["nodes"][2]["name"] = serde_json::json!("arm");
    });
    fixture.reimport_from_inspector();
    assert_eq!(
        fixture.output("notice-0").unwrap(),
        "Bone root / joint is gone from this skeleton, so its selection was cleared."
    );
    assert_eq!(fixture.output("bone").unwrap(), "Select a bone in Asset Structure.");
    let snapshot = fixture.thread.handle().read().snapshot;
    assert_eq!(snapshot.presentation.structure_selection.element_id, "");
    assert_eq!(fixture.preview().asset_id, clip);

    // A source the importer refuses leaves the preview on what was last read.
    let pose = fixture.preview().frame.pose.clone();
    std::fs::write(fixture.root().join("assets/hero.gltf"), "not a glTF").unwrap();
    fixture.reimport_from_inspector();
    assert_eq!(fixture.preview().asset_id, clip);
    assert_eq!(fixture.preview().frame.pose, pose);
    fixture.finish();
}

#[test]
fn another_rigs_skeleton_is_refused_as_the_runtime_would_refuse_it() {
    let mut fixture = SkeletalClipFixture::new(&[("hero", 1.0), ("guest", 2.0)]);
    let clip = fixture.asset(CLIP, "hero");
    let guest: acacia_core::AssetId = fixture.asset(SKELETON, "guest").parse().unwrap();
    let own: acacia_core::AssetId = fixture.asset(SKELETON, "hero").parse().unwrap();
    fixture.open_clip(&clip);
    assert_eq!(fixture.preview().facts.skeleton_id, Some(own));
    assert_eq!(fixture.output("pose-error"), None);
    let own_label = fixture.text("animation-preview-skeleton");

    let mut clicks = 0;
    while fixture.preview().facts.skeleton_id != Some(guest) {
        fixture.click("animation-preview-skeleton");
        clicks += 1;
        assert!(clicks <= 3);
    }
    let error = fixture.output("pose-error").unwrap();
    assert!(error.contains("map"), "{error}");
    assert!(fixture.preview().frame.pose.is_err());
    assert_eq!(fixture.text("preview-detail"), error);
    // Curves stay inspectable without a pose.
    assert!(!fixture.lanes().is_empty());

    while fixture.preview().facts.skeleton_id != Some(own) {
        fixture.click("animation-preview-skeleton");
        clicks += 1;
        assert!(clicks <= 6);
    }
    assert_eq!(fixture.preview().facts.skeleton_id, Some(own));
    assert_eq!(fixture.output("pose-error"), None);
    assert_eq!(fixture.text("animation-preview-skeleton"), own_label);
    fixture.finish();
}

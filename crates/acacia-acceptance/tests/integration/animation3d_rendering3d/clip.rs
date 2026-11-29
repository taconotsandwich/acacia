//! An imported skeletal clip in the Animation panel, beside Asset Structure and
//! the asset preview, which labels the clip's pose where a 3D renderer draws it.

use acacia_animation3d_editor::clip_preview::ClipPreviewSnapshot;
use acacia_editor::{presentation::asset_structure::AssetStructurePanel, session::EditorSession};
use acacia_editor_host::editor_services::EditorServices;

use super::*;

const CLIP: &str = "acacia.animation3d.animationclip3d";
const SKELETON: &str = "acacia.animation3d.skeleton";

struct SkeletalClipFixture {
    temp: tempfile::TempDir,
    app: App,
    thread: SessionThread,
    entity: acacia_core::Entity,
}

impl SkeletalClipFixture {
    /// A project holding one imported glTF rig per name.
    fn new(rigs: &'static [(&'static str, f32)]) -> Self {
        crate::initialize_editor_registry();
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("clips");
        let thread = SessionThread::spawn_services(move || {
            EditorSession::create_project(&root, None).unwrap();
            let path = root.join("acacia.toml");
            let mut manifest: toml::Table =
                toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
            let enabled = manifest["engine"]["packages"]["enabled"]
                .as_array_mut()
                .unwrap();
            for package in ["acacia-animation3d", "acacia-import-gltf"] {
                enabled.push(toml::Value::from(package));
            }
            std::fs::write(path, toml::to_string(&manifest).unwrap()).unwrap();
            let (_, mut session) = acacia_editor_host::project_init::open_project(&root).unwrap();
            for (name, rest_y) in rigs {
                rig::write_rig(&root.join("assets"), name, *rest_y);
                let imported = session.import_asset(&format!("assets/{name}.gltf"));
                assert!(imported.is_success(), "{imported:?}");
            }
            EditorServices::headless(session)
        })
        .unwrap();
        let (app, thread, entity) = fixture_from(thread);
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
        show(&mut self.app, "assets", "animation");
        show(&mut self.app, "world-hierarchy", "asset-structure");
        show(&mut self.app, "viewport", "asset-preview");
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

    fn element(&self, id: &str) -> acacia_ui_api::UiElementId {
        let store = self.app.world.resource::<UiDocumentStore>();
        store.get(self.entity).unwrap().element_handle(id).unwrap()
    }

    fn text(&self, id: &str) -> String {
        let store = self.app.world.resource::<UiDocumentStore>();
        acacia_ui_mount::presentation_text(store.get(self.entity).unwrap(), self.element(id))
            .unwrap()
    }

    fn output(&self, row: &str) -> Option<String> {
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(self.entity).unwrap();
        let value = document.collection_item_handle(
            document.element_handle("animation-outputs").unwrap(),
            &acacia_ui_mount::UiSelectionKey::Text(row.into()),
            "animation-output-value",
        )?;
        acacia_ui_mount::presentation_text(document, value).ok()
    }

    fn lanes(&self) -> Vec<String> {
        let snapshot = self.thread.handle().read().snapshot;
        let panel = snapshot.animation_panel.as_ref().unwrap();
        panel.lanes.iter().map(|lane| lane.id.clone()).collect()
    }

    fn click(&mut self, id: &str) {
        let point = center(&self.app, self.entity, self.element(id));
        click_at(&mut self.app, point);
    }

    fn click_item(&mut self, view: &str, key: &str, local: &str) {
        let point = center(
            &self.app,
            self.entity,
            item(&self.app, self.entity, view, key, local),
        );
        click_at(&mut self.app, point);
    }

    fn click_structure_row(&mut self, row: &str) {
        self.click_item("asset-structure", row, "structure-row");
    }

    /// Press the playhead ruler at `fraction` of the clip and let go.
    fn scrub(&mut self, fraction: f32) {
        let [x, y, width, _] = rect(&self.app, self.entity, self.element("animation-scrub"));
        let point = [x + width * fraction, y + 16.0];
        pointer_frame(&mut self.app, point, true);
        pointer_frame(&mut self.app, point, false);
        run_until_idle(&mut self.app);
    }

    fn finish(mut self) {
        self.app.shutdown().unwrap();
        self.thread.stop().unwrap();
    }
}

fn joint_height(preview: &ClipPreviewSnapshot) -> f32 {
    let pose = preview.frame.pose.as_ref().unwrap();
    pose.bones[1].local.translation.y
}

#[test]
fn an_imported_clip_shows_its_bones_and_scrubs_through_the_runtime_sampler() {
    let mut fixture = SkeletalClipFixture::new(&[("hero", 1.0)]);
    let clip = fixture.asset(CLIP, "hero");
    let source = std::fs::read(fixture.root().join("assets/hero.gltf")).unwrap();
    fixture.open_clip(&clip);

    // Clip selection and duration.
    assert_eq!(fixture.preview().asset_id, clip);
    assert_ne!(fixture.text("animation-clip-choice"), "Choose clip");
    assert_eq!(fixture.text("animation-preview-time"), "0.000 / 1.000 s");
    assert!(fixture.output("clip").unwrap().starts_with("1.000 s at "));
    assert_eq!(fixture.output("tracks").unwrap(), "1 bone, 0 morph");
    assert_eq!(fixture.text("preview-label"), "Animation clip preview");
    assert!(
        fixture
            .text("preview-detail")
            .starts_with("0.000 / 1.000 s.")
    );

    // The hierarchy the clip plays on, and a bone picked from it.
    let panel = AssetStructurePanel::from_snapshot(&fixture.thread.handle().read().snapshot);
    let bones: Vec<_> = panel
        .rows
        .iter()
        .filter(|row| row.id.starts_with("bone:"))
        .map(|row| (row.id.as_str(), row.name.as_str(), row.depth))
        .collect();
    assert_eq!(bones[0].0, "bone:0");
    assert_eq!(bones[1].0, "bone:1");
    assert!(bones[1].1.contains("joint"), "{bones:?}");
    assert!(bones[1].2 > bones[0].2, "{bones:?}");
    let unfocused = fixture.lanes();
    assert!(
        unfocused.contains(&"bone-1-translations".to_string()),
        "{unfocused:?}"
    );
    assert_eq!(
        fixture.output("bone").unwrap(),
        "Select a bone in Asset Structure."
    );
    assert_eq!(fixture.output("bone-local"), None);
    // Picking a bone narrows the curves to it.
    fixture.click_structure_row("bone:0");
    let focused = fixture.lanes();
    assert!(
        !focused.iter().any(|lane| lane.starts_with("bone-1-")),
        "{focused:?}"
    );
    fixture.click_structure_row("bone:1");
    assert_eq!(fixture.output("bone").unwrap(), "root / joint");
    let focused = fixture.lanes();
    assert!(
        focused.contains(&"bone-1-translations".to_string()),
        "{focused:?}"
    );

    // Every form a consumer of the pose reads, moved by scrubbing.
    assert!((joint_height(&fixture.preview()) - 1.0).abs() < 0.001);
    let at_start = fixture.output("bone-local").unwrap();
    assert!(at_start.contains("[0.000, 1.000, 0.000]"), "{at_start}");
    let socket_at_start = fixture.output("bone-socket").unwrap();
    let skinning_at_start = fixture.output("bone-skinning").unwrap();
    let physics_at_start = fixture.output("bone-physics").unwrap();
    fixture.scrub(0.5);
    let preview = fixture.preview();
    assert!(
        (preview.frame.time - 0.5).abs() < 0.01,
        "{}",
        preview.frame.time
    );
    assert!((joint_height(&preview) - 1.5).abs() < 0.01);
    assert_ne!(fixture.output("bone-local").unwrap(), at_start);
    assert_ne!(fixture.output("bone-socket").unwrap(), socket_at_start);
    assert_ne!(fixture.output("bone-skinning").unwrap(), skinning_at_start);
    assert_ne!(fixture.output("bone-physics").unwrap(), physics_at_start);
    assert!(fixture.text("animation-preview-time").starts_with("0.5"));
    assert!(fixture.text("preview-detail").starts_with("0.5"));

    // Inspecting edits nothing.
    assert_eq!(
        std::fs::read(fixture.root().join("assets/hero.gltf")).unwrap(),
        source
    );

    // Selecting something else ends the preview.
    let skeleton = fixture.asset(SKELETON, "hero");
    fixture
        .thread
        .handle()
        .with_session(move |session| session.select_asset(&skeleton))
        .unwrap();
    run_until_idle(&mut fixture.app);
    assert!(
        fixture
            .thread
            .handle()
            .read()
            .snapshot
            .extensions
            .get::<ClipPreviewSnapshot>()
            .is_none()
    );
    assert_eq!(fixture.output("clip"), None);
    assert_eq!(fixture.text("animation-clip-choice"), "Choose clip");

    // The picker's None row clears the choice.
    fixture.click("animation-clip-choice");
    fixture.click_item("field-options", "value\n", "field-option");
    run_until_idle(&mut fixture.app);
    assert_eq!(
        fixture.thread.handle().read().snapshot.selected_asset_id,
        ""
    );
    fixture.finish();
}

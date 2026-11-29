//! The sprite clip workflows, driven the way a person drives them: the Animation
//! panel's controls, on a real project whose sprites were really imported. Time is
//! the test's own. A playing preview asks for frames on the wall clock, so these
//! step frames one at a time instead of running until the editor is idle.

use std::path::{Path, PathBuf};

use acacia_editor::session::EditorSession;
use acacia_editor::state::{AnimationPanelView, AnimationPreviewView};

use super::animation::{text_value, type_value};
use super::*;
use acacia_editor_ui::thumbnails::EditorThumbnails;

#[path = "animation_sprite/authoring.rs"]
mod authoring;
#[path = "animation_sprite/diagnostics.rs"]
mod diagnostics;
#[path = "animation_sprite/playback.rs"]
mod playback;

const CLIP: &str = "assets/animations/idle.acaciadata";
const SPRITE_KIND: &str = "acacia.render2d.sprite";

struct SpriteProject {
    _temp: tempfile::TempDir,
    root: PathBuf,
    app: App,
    thread: SessionThread,
    entity: acacia_core::Entity,
    /// The clip's asset id.
    clip: String,
    /// What each sprite's asset is called: its id, and its `project://` key.
    sprites: Vec<(String, String)>,
}

fn clip_document(frames: &[(&str, f64)]) -> String {
    let mut document = String::from(
        "type = \"acacia.animation2d.spriteanimationclip\"\n\
         schema = \"acacia.sprite_animation_clip\"\n\
         name = \"idle\"\n\
         repeat_count = 0\n\
         direction = \"forward\"\n",
    );
    for (sprite, duration) in frames {
        document.push_str(&format!(
            "[[frames]]\nsprite = \"{sprite}\"\nduration = {duration}\n"
        ));
    }
    document
}

fn hero(index: usize) -> String {
    format!("assets/sprites/hero{index}.png")
}

fn write_hero(root: &Path, index: usize) {
    std::fs::write(
        root.join(hero(index)),
        include_bytes!("../../../../acacia-editor-app/assets/ui/icons/flag.png"),
    )
    .unwrap();
}

/// A project with three imported single-sprite images.
fn sprite_project(root: &Path) -> EditorSession {
    crate::initialize_editor_registry();
    EditorSession::create_project(root, None).unwrap();
    let path = root.join("acacia.toml");
    let mut manifest = std::fs::read_to_string(&path)
        .unwrap()
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    manifest["engine"]["packages"]["enabled"]
        .as_array_mut()
        .unwrap()
        .push("acacia-animation2d");
    std::fs::write(path, manifest.to_string()).unwrap();
    let (_, mut session) = acacia_editor_host::project_init::open_project(root).unwrap();
    std::fs::create_dir_all(root.join("assets/sprites")).unwrap();
    for index in 0..3 {
        write_hero(root, index);
        let relative = hero(index);
        let registered = session.register_asset(&relative);
        assert!(registered.is_success(), "{registered:?}");
        let id = session
            .snapshot()
            .assets
            .into_iter()
            .find(|asset| asset.path == relative)
            .unwrap()
            .id;
        let kind = session.set_asset_field(&id, "/asset_kind", "sprite");
        assert!(kind.is_success(), "{kind:?}");
        let imported = session.reimport_asset(&id);
        assert!(imported.is_success(), "{imported:?}");
    }
    session
}

fn sprites_in(session: &EditorSession) -> Vec<(String, String)> {
    let assets = session.snapshot().assets;
    (0..3)
        .map(|index| {
            let prefix = format!("{}#", hero(index));
            let sprite = assets
                .iter()
                .find(|asset| asset.kind == SPRITE_KIND && asset.path.starts_with(&prefix))
                .unwrap_or_else(|| panic!("{prefix} imported no sprite"));
            (sprite.id.clone(), format!("project://{}", sprite.path))
        })
        .collect()
}

/// Open the panel on the project's clip, in a session opened fresh from disk.
fn open_panel(root: PathBuf) -> (App, SessionThread, acacia_core::Entity) {
    let thread = SessionThread::spawn(move || {
        let (_, mut session) = acacia_editor_host::project_init::open_project(&root).unwrap();
        let clip = session
            .snapshot()
            .assets
            .into_iter()
            .find(|asset| asset.path == CLIP)
            .unwrap()
            .id;
        assert!(session.select_asset(&clip).is_success());
        session
    })
    .unwrap();
    let (mut app, thread, entity) = fixture_from(thread);
    asset_preview::show(&mut app, "assets", "animation");
    run_until_idle(&mut app);
    (app, thread, entity)
}

/// A clip of three imported sprites lasting 0.1, 0.2 and 0.3 seconds.
fn fixture() -> SpriteProject {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("sprites");
    let made = root.clone();
    let thread = SessionThread::spawn(move || {
        let mut session = sprite_project(&made);
        let sprites = sprites_in(&session);
        let path = made.join(CLIP);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            path,
            clip_document(&[
                (&sprites[0].1, 0.1),
                (&sprites[1].1, 0.2),
                (&sprites[2].1, 0.3),
            ]),
        )
        .unwrap();
        let registered = session.register_asset(CLIP);
        assert!(registered.is_success(), "{registered:?}");
        session
    })
    .unwrap();
    thread.stop().unwrap();
    let (app, thread, entity) = open_panel(root.clone());
    let (clip, sprites) = thread
        .handle()
        .with_session(|session| {
            let clip = session
                .snapshot()
                .assets
                .into_iter()
                .find(|asset| asset.path == CLIP)
                .unwrap()
                .id;
            (clip, sprites_in(session))
        })
        .unwrap();
    SpriteProject {
        _temp: temp,
        root,
        app,
        thread,
        entity,
        clip,
        sprites,
    }
}

impl SpriteProject {
    fn panel(&self) -> AnimationPanelView {
        let snapshot = self.thread.handle().read().snapshot;
        snapshot.animation_panel.clone().unwrap()
    }

    fn preview(&self) -> AnimationPreviewView {
        let snapshot = self.thread.handle().read().snapshot;
        snapshot.animation_preview.clone().unwrap()
    }

    fn selected(&self) -> usize {
        let snapshot = self.thread.handle().read().snapshot;
        snapshot
            .animation_selection
            .selected
            .as_ref()
            .unwrap()
            .index
    }

    fn playhead(&self) -> f32 {
        self.thread
            .handle()
            .read()
            .snapshot
            .animation_selection
            .playhead
    }

    fn source(&self) -> Vec<u8> {
        std::fs::read(self.root.join(CLIP)).unwrap()
    }

    fn document(&self) -> toml_edit::DocumentMut {
        String::from_utf8(self.source()).unwrap().parse().unwrap()
    }

    /// The saved frames: what each references and how long it lasts.
    fn frames(&self) -> Vec<(String, f64)> {
        self.document()["frames"]
            .as_array_of_tables()
            .unwrap()
            .iter()
            .map(|frame| {
                (
                    frame["sprite"].as_str().unwrap().to_owned(),
                    frame["duration"].as_float().unwrap(),
                )
            })
            .collect()
    }

    fn text(&self, id: &str) -> String {
        text_value(&self.app, self.entity, id)
    }

    fn shown(&self, id: &str) -> bool {
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(self.entity).unwrap();
        acacia_ui_mount::presentation_visible(document, document.element_handle(id).unwrap())
            .unwrap()
    }

    fn has_class(&self, element: acacia_ui_api::UiElementId, class: &str) -> bool {
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(self.entity).unwrap();
        document
            .view()
            .classes(document.resolve(element).unwrap())
            .iter()
            .any(|token| token == class)
    }

    fn key_element(&self, index: usize, local: &str) -> acacia_ui_api::UiElementId {
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(self.entity).unwrap();
        document
            .collection_item_handle(
                document.element_handle("animation-keys").unwrap(),
                &acacia_ui_mount::UiSelectionKey::Text(index.to_string()),
                local,
            )
            .unwrap()
    }

    /// Click a button while nothing is playing.
    fn click(&mut self, id: &str) {
        let point = menus::point(&self.app, self.entity, id, None);
        click_at(&mut self.app, point);
    }

    /// Click a button that may start or stop a preview, and run the frame after.
    fn press(&mut self, id: &str) {
        let point = menus::point(&self.app, self.entity, id, None);
        pointer_frame(&mut self.app, point, true);
        pointer_frame(&mut self.app, point, false);
        host_frame(&mut self.app);
    }

    /// Run the one frame a host runs `seconds` after the last.
    fn elapse(&mut self, seconds: f32) {
        self.app
            .world
            .resource_mut::<acacia_window::WindowInputFrames>()
            .begin_frame();
        host_frame_after(&mut self.app, seconds);
    }

    fn select_frame(&mut self, index: usize) {
        let key = self.key_element(index, "animation-key");
        let point = {
            let store = self.app.world.resource::<UiDocumentStore>();
            let document = store.get(self.entity).unwrap();
            let rect =
                acacia_ui_mount::presentation_element_rect(&self.app.world, document, key).unwrap();
            // A frame with no duration sits on the panel's edge, half clipped.
            [rect.x + 6.0, rect.y + rect.height.get() / 2.0]
        };
        click_at(&mut self.app, point);
        assert_eq!(self.selected(), index);
    }

    /// The point on the ruler that shows `fraction` of the timeline.
    fn ruler(&self, fraction: f32) -> [f32; 2] {
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(self.entity).unwrap();
        let rect = acacia_ui_mount::presentation_element_rect(
            &self.app.world,
            document,
            document.element_handle("animation-scrub").unwrap(),
        )
        .unwrap();
        [rect.x + rect.width.get() * fraction, rect.y + 12.0]
    }

    fn enter(&mut self, id: &str, value: &str) {
        type_value(&mut self.app, self.entity, id, value);
        viewport::keys(&mut self.app, &[("Enter", true), ("Enter", false)]);
    }

    fn undo(&mut self) {
        let result = self
            .thread
            .handle()
            .command(|session| session.undo())
            .unwrap();
        assert!(result.is_success(), "{result:?}");
        run_until_idle(&mut self.app);
    }

    fn redo(&mut self) {
        let result = self
            .thread
            .handle()
            .command(|session| session.redo())
            .unwrap();
        assert!(result.is_success(), "{result:?}");
        run_until_idle(&mut self.app);
    }

    fn reimport_clip(&mut self) -> bool {
        let clip = self.clip.clone();
        let result = self
            .thread
            .handle()
            .command(move |session| session.reimport_asset(&clip))
            .unwrap();
        run_until_idle(&mut self.app);
        result.is_success()
    }

    /// What the file watcher does when it sees the clip's file change.
    fn watcher_reimport_clip(&mut self) {
        let source = self.root.join(CLIP);
        let result = self
            .thread
            .handle()
            .command(move |session| {
                let completion = session
                    .project_import_service()
                    .unwrap()
                    .import_files_with_progress(
                        std::slice::from_ref(&source),
                        acacia_import::ImportOptions::default(),
                        &acacia_import::ImportBatchCancellation::new(),
                        |_| {},
                    )
                    .unwrap();
                let acacia_import::ImportBatchCompletion::Published {
                    outcomes,
                    generation_sha256,
                } = completion
                else {
                    panic!("nothing cancelled this import");
                };
                session.apply_background_import(&outcomes, &generation_sha256)
            })
            .unwrap();
        assert!(result.is_success(), "{result:?}");
        run_until_idle(&mut self.app);
    }

    fn refresh_assets(&mut self) {
        let result = self
            .thread
            .handle()
            .command(|session| session.refresh_assets())
            .unwrap();
        assert!(result.is_success(), "{result:?}");
        run_until_idle(&mut self.app);
    }

    fn finish(mut self) {
        self.app.shutdown().unwrap();
        self.thread.stop().unwrap();
    }
}

fn close(left: f32, right: f32) -> bool {
    (left - right).abs() < 1e-4
}

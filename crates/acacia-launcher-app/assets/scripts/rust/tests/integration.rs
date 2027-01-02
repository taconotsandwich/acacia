extern crate acacia_launcher_ui;

#[path = "launcher/delete.rs"]
mod delete;
#[path = "launcher/framework.rs"]
mod framework;
#[path = "launcher/inspector.rs"]
mod inspector;
#[path = "launcher/keys.rs"]
mod keys;
#[path = "launcher/new_project.rs"]
mod new_project;
#[path = "launcher/notices.rs"]
mod notices;
#[path = "launcher/parity.rs"]
mod parity;
#[path = "launcher/progress.rs"]
mod progress;
#[path = "launcher/projects.rs"]
mod projects;
#[path = "launcher/rename_project.rs"]
mod rename_project;
#[path = "launcher/settings.rs"]
mod settings;

use acacia_app::{App, SortLayer, SortOrder};
use acacia_core::{Entity, Vector2};
use acacia_engine_identity::EngineBuildIdentity;
use acacia_launcher::config::{EditorSession, LauncherConfig};
use acacia_launcher::presentation::{LauncherController, ProjectRemoval};
use acacia_launcher::project::template_presets;
use acacia_launcher::store::LauncherStore;
use acacia_launcher_ui::state::LauncherState;
use acacia_loader::{
    Handle,
    loader::{AssetLoader, LoadContext},
};
use acacia_runtime::NativeScriptHost;
use acacia_script_fields::PendingScriptFields;
use acacia_ui_mount::engine::UICanvasDocumentHandle;
use acacia_window::{
    PRIMARY_WINDOW_ID, TextInputClaims, WindowCommands, WindowEvent, WindowEventKind, WindowInputFrames, WindowMenus,
    WindowState, WindowTextEvent, Windows,
};
use {
    acacia_node::{NodeAsset, NodeAssetLoader},
    acacia_ui::UIPlugin,
    acacia_ui_mount::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas, UIDocumentStore},
};

struct Fixture {
    app: App,
    canvas: Entity,
    directory: tempfile::TempDir,
}

/// The build the fixture launcher says it came from.
const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

fn engine(dirty: bool) -> EngineBuildIdentity {
    EngineBuildIdentity::new("0.4.0".into(), COMMIT.into(), dirty).unwrap()
}

impl Fixture {
    fn new() -> Self {
        Self::with(engine(false), &[])
    }

    /// A launcher from the build `engine`, with this test's process on record
    /// as the editor of each project in `running`, named as created later.
    fn with(engine: EngineBuildIdentity, running: &[&str]) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let projects = directory.path().join("projects");
        let controller = LauncherController::new(
            LauncherStore::at(directory.path().join("user-data")),
            LauncherConfig {
                active_sessions: running
                    .iter()
                    .map(|name| EditorSession {
                        project_path: projects.join(name),
                        pid: std::process::id(),
                    })
                    .collect(),
                project_root: projects,
                package_root: directory.path().join("packages"),
                ..Default::default()
            },
            None,
        );
        let mut app = App::new();
        app.world.register_event::<acacia_loader::AssetEvent>();
        app.add_plugin(acacia_input::InputPlugin);
        app.add_plugin(UIPlugin);
        let primary = WindowState {
            width: 1120,
            height: 720,
            ..Default::default()
        };
        app.add_resource(Windows::from_primary(primary.clone()));
        app.add_resource(primary);
        app.add_resource(WindowCommands::default());
        app.add_resource(WindowMenus::default());
        app.add_resource(WindowInputFrames::default());
        app.add_resource(acacia_input::engine::input_new());
        app.add_resource(LauncherState::new(controller, template_presets().unwrap(), engine));
        NativeScriptHost::expose_resource::<WindowInputFrames>(&mut app).unwrap();
        NativeScriptHost::expose_resource::<WindowCommands>(&mut app).unwrap();
        NativeScriptHost::expose_resource::<WindowMenus>(&mut app).unwrap();
        NativeScriptHost::expose_resource::<Windows>(&mut app).unwrap();
        NativeScriptHost::expose_resource::<TextInputClaims>(&mut app).unwrap();
        NativeScriptHost::expose_resource::<acacia_ui_mount::UITextEditQueue>(&mut app).unwrap();
        NativeScriptHost::expose_resource::<LauncherState>(&mut app).unwrap();
        NativeScriptHost::wire(&mut app).unwrap();
        PendingScriptFields::register(&mut app.world);
        let handle = Handle::new(acacia_core::AssetId::new());
        assert!(acacia_loader::engine::handle_set_loading(&handle));
        assert!(acacia_loader::engine::handle_set_loaded(&handle, Self::document()));
        let canvas = app.world.spawn();
        app.world.add_component(
            canvas,
            UICanvas::default()
                .with_document_id_handle(handle)
                .with_mode(RenderMode::ScreenSpaceOverlay)
                .with_scale_mode(CanvasScaleMode::ConstantPixelSize)
                .with_target_window(PRIMARY_WINDOW_ID)
                .with_sort_layer(SortLayer::new(1))
                .with_sort_order(SortOrder::new(0))
                .with_reference_resolution(Vector2::new(1120.0, 720.0))
                .with_screen_match_mode(CanvasScreenMatchMode::MatchWidthOrHeight)
                .with_match_width_or_height(0.5)
                .with_pixels_per_unit(100.0)
                .with_world_size(Vector2::new(1.0, 1.0))
                .with_depth_test(false)
                .with_face_camera(false),
        );
        let mut scripts = PendingScriptFields::default();
        scripts.insert_authored_fields_with_enabled(
            "acacia_launcher_ui::LauncherShell".into(),
            acacia_binary::binary_value::encode_table(&acacia_binary::Table::new()).unwrap(),
            true,
        );
        app.world.add_component(canvas, scripts);
        NativeScriptHost::attach_authored(&mut app).unwrap();
        app.run_once();
        let mut fixture = Self { app, canvas, directory };
        fixture.settle();
        fixture
    }

    fn document() -> NodeAsset {
        let markup = [
            ("theme.css", include_str!("../../../ui/theme.css")),
            ("launcher.css", include_str!("../../../ui/launcher.css")),
        ]
        .into_iter()
        .fold(
            include_str!("../../../ui/launcher.html").to_owned(),
            |markup, (href, css)| {
                markup.replace(
                    &format!("<link rel=\"stylesheet\" href=\"{href}\">"),
                    &format!("<style>{css}</style>"),
                )
            },
        );
        let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap();
        let entry = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/launcher.html");
        let source = acacia_ui_compiler::source::resolve_ui_source(&entry, &markup).unwrap();
        let compiled = acacia_ui_compiler::compile_ui_source(entry.to_str().unwrap(), &source, &manifest).unwrap();
        let bytes = acacia_node::binary::write::write_binary(acacia_node::engine::node_asset_file(&compiled)).unwrap();
        NodeAssetLoader
            .load(&bytes, &mut LoadContext::new(acacia_core::AssetId::new()))
            .unwrap()
    }

    fn settle(&mut self) {
        for _ in 0..4 {
            self.app.update();
        }
    }

    fn reload_document(&mut self) {
        let handle = self
            .app
            .world
            .get_component::<UICanvas>(self.canvas)
            .unwrap()
            .document_id_handle()
            .clone();
        assert!(acacia_loader::engine::handle_reload_with(&handle, Self::document()));
        self.app
            .world
            .send_event(acacia_loader::AssetEvent::Reloaded { id: handle.id() });
        self.settle();
    }

    fn element(&self, id: &str) -> Entity {
        self.app
            .world
            .resource::<UIDocumentStore>()
            .get(self.canvas)
            .unwrap()
            .element_handle(&self.app.world, id)
            .unwrap()
    }

    fn item(&self, view: &str, key: &str, id: &str) -> Entity {
        let store = self.app.world.resource::<UIDocumentStore>();
        let document = store.get(self.canvas).unwrap();
        document
            .collection_item_handle(
                &self.app.world,
                document.element_handle(&self.app.world, view).unwrap(),
                &acacia_ui_mount::UISelectionKey::Text(key.into()),
                id,
            )
            .unwrap()
    }

    /// The middle of a visible `element`.
    fn center(&self, element: Entity) -> [f32; 2] {
        let store = self.app.world.resource::<UIDocumentStore>();
        let document = store.get(self.canvas).unwrap();
        let rect = acacia_ui_mount::presentation_element_rect(&self.app.world, document, element).unwrap();
        assert!(!document.is_hidden_at(&self.app.world, document.resolve(&self.app.world, element).unwrap()));
        assert!(rect.width.get() > 0.0 && rect.height.get() > 0.0, "{rect:?}");
        [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0]
    }

    /// The words of the tooltip shown while the pointer rests on the middle
    /// of `element`.
    fn hint(&mut self, element: Entity) -> Option<String> {
        let point = self.center(element);
        let mut frames = self.app.world.resource_mut::<WindowInputFrames>();
        frames.begin_frame();
        frames.drive_pointer(PRIMARY_WINDOW_ID, point, &[]);
        self.app.update();
        self.app.world.resource_mut::<WindowInputFrames>().begin_frame();
        self.settle();
        let store = self.app.world.resource::<UIDocumentStore>();
        let views = acacia_ui_mount::UIWorldViews::new(&self.app.world);
        let view = views.tree(store.get(self.canvas).unwrap());
        let mut open = view
            .pre_order()
            .filter(|&node| view.is_open_popup(node) && view.classes(node).iter().any(|class| class == "tooltip"));
        let tooltip = open.next()?;
        assert_eq!(open.next(), None, "one tooltip at a time");
        Some(words(view, tooltip))
    }

    fn click(&mut self, element: Entity) {
        let point = self.center(element);
        self.click_at(point);
    }

    /// Press and release the left button at `point` in the window.
    fn click_at(&mut self, point: [f32; 2]) {
        for buttons in [&["LeftButton"][..], &[][..]] {
            let mut frames = self.app.world.resource_mut::<WindowInputFrames>();
            frames.begin_frame();
            frames.drive_pointer(PRIMARY_WINDOW_ID, point, buttons);
            self.app.update();
        }
        self.app.world.resource_mut::<WindowInputFrames>().begin_frame();
        self.settle();
    }

    fn double_click(&mut self, element: Entity) {
        let point = self.center(element);
        for buttons in [&["LeftButton"][..], &[][..], &["LeftButton"][..], &[][..]] {
            let mut frames = self.app.world.resource_mut::<WindowInputFrames>();
            frames.begin_frame();
            frames.drive_pointer(PRIMARY_WINDOW_ID, point, buttons);
            self.app.update();
        }
        self.app.world.resource_mut::<WindowInputFrames>().begin_frame();
        self.settle();
    }

    fn secondary(&mut self, element: Entity) {
        let point = self.center(element);
        for buttons in [&["RightButton"][..], &[][..]] {
            let mut frames = self.app.world.resource_mut::<WindowInputFrames>();
            frames.begin_frame();
            frames.drive_pointer(PRIMARY_WINDOW_ID, point, buttons);
            self.app.update();
        }
        self.app.world.resource_mut::<WindowInputFrames>().begin_frame();
        self.settle();
    }

    fn popup_open(&self, id: &str) -> bool {
        let store = self.app.world.resource::<UIDocumentStore>();
        let document = store.get(self.canvas).unwrap();
        let views = acacia_ui_mount::UIWorldViews::new(&self.app.world);
        let view = views.tree(document);
        document
            .resolve(&self.app.world, self.element(id))
            .is_ok_and(|node| view.is_open_popup(node))
    }

    /// Press `key` and let it go with `held` down around it, in one frame, as
    /// the platform reports a chord. Keys are named as the device names them.
    fn press(&mut self, held: &[&str], key: &str) {
        let mut frames = self.app.world.resource_mut::<WindowInputFrames>();
        frames.begin_frame();
        let edges = held
            .iter()
            .map(|name| (*name, true))
            .chain([(key, true), (key, false)])
            .chain(held.iter().rev().map(|name| (*name, false)));
        for (name, pressed) in edges {
            frames.ingest(&WindowEvent {
                id: PRIMARY_WINDOW_ID,
                kind: WindowEventKind::KeyboardInput {
                    control_path: format!("Keyboard/{name}"),
                    pressed,
                },
            });
        }
        self.app.update();
        self.app.world.resource_mut::<WindowInputFrames>().begin_frame();
        self.settle();
    }

    /// Commit `text` from the platform's input method in one frame, as it
    /// reports typing that has finished composing.
    fn commit_text(&mut self, text: &str) {
        let mut frames = self.app.world.resource_mut::<WindowInputFrames>();
        frames.begin_frame();
        frames.ingest(&WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: WindowEventKind::Text(WindowTextEvent::Committed(text.into())),
        });
        self.app.update();
        self.app.world.resource_mut::<WindowInputFrames>().begin_frame();
        self.settle();
    }

    /// Whether keyboard focus is on `element`.
    fn focused(&self, element: Entity) -> bool {
        let store = self.app.world.resource::<UIDocumentStore>();
        let document = store.get(self.canvas).unwrap();
        document.focused_node.is_some() && document.focused_node == document.resolve(&self.app.world, element).ok()
    }

    /// Switch away from the window and back, as the user does after changing
    /// projects on disk.
    fn refocus(&mut self) {
        for focused in [false, true] {
            let mut frames = self.app.world.resource_mut::<WindowInputFrames>();
            frames.begin_frame();
            frames.ingest(&WindowEvent {
                id: PRIMARY_WINDOW_ID,
                kind: WindowEventKind::Focused(focused),
            });
            self.app.update();
        }
        self.app.world.resource_mut::<WindowInputFrames>().begin_frame();
        self.settle();
    }

    fn text(&mut self, id: &str, value: &str) {
        let element = self.element(id);
        let source = self
            .app
            .world
            .resource_scope::<UIDocumentStore, _>(|world, mut store| {
                let document = store.get_mut(self.canvas).unwrap();
                acacia_ui_mount::set_presentation_text(world, document, element, value).unwrap();
                let node = document.resolve(world, element).unwrap();
                acacia_ui_mount::UIActionSource::new(world, document, node)
            })
            .unwrap();
        {
            let store = self.app.world.resource::<UIDocumentStore>();
            let document = store.get(self.canvas).unwrap();
            let mut queue = self
                .app
                .world
                .resources()
                .borrow_mut::<acacia_events::EngineEventQueue>()
                .unwrap();
            queue.begin_frame();
            let mut stream = acacia_ui_mount::UIActionSink::new(&mut queue);
            assert!(stream.push_mounted(
                &self.app.world,
                document,
                self.canvas,
                source,
                acacia_core::WindowId::PRIMARY,
                acacia_ui_api::UIEventKey::input(acacia_ui_api::UIPropertyId::TEXT),
                acacia_ui_api::UIActionModifiers::NONE,
                acacia_ui_api::UIActionPayload::new(acacia_ui_api::UIActionPayloadData::Value(
                    acacia_ui_api::UIValue::Text(value.to_owned())
                ))
            ));
        }
        while acacia_ui_mount::action_events::dispatch::dispatch_next(&mut self.app.world).is_some() {}
        self.settle();
    }

    fn selected_key(&self, id: &str) -> Option<acacia_ui_mount::UISelectionKey> {
        let store = self.app.world.resource::<UIDocumentStore>();
        acacia_ui_mount::presentation_selected_key(&self.app.world, store.get(self.canvas).unwrap(), self.element(id))
            .unwrap()
    }

    fn state(&self) -> impl std::ops::Deref<Target = LauncherState> + '_ {
        self.app.world.resource::<LauncherState>()
    }

    /// Whether `element` is shown.
    fn shows(&self, element: Entity) -> bool {
        let store = self.app.world.resource::<UIDocumentStore>();
        let document = store.get(self.canvas).unwrap();
        let views = acacia_ui_mount::UIWorldViews::new(&self.app.world);
        views
            .tree(document)
            .is_displayed(document.resolve(&self.app.world, element).unwrap())
    }

    /// The text of the label or field `element`.
    fn label(&self, element: Entity) -> String {
        let store = self.app.world.resource::<UIDocumentStore>();
        acacia_ui_mount::presentation_text(&self.app.world, store.get(self.canvas).unwrap(), element).unwrap()
    }

    fn has_class(&self, element: Entity, class: &str) -> bool {
        let store = self.app.world.resource::<UIDocumentStore>();
        let document = store.get(self.canvas).unwrap();
        let node = document.resolve(&self.app.world, element).unwrap();
        let views = acacia_ui_mount::UIWorldViews::new(&self.app.world);
        views.tree(document).classes(node).iter().any(|name| name == class)
    }

    /// Whether `element` is disabled.
    fn disabled(&self, element: Entity) -> bool {
        let store = self.app.world.resource::<UIDocumentStore>();
        let document = store.get(self.canvas).unwrap();
        let views = acacia_ui_mount::UIWorldViews::new(&self.app.world);
        views
            .tree(document)
            .is_disabled(document.resolve(&self.app.world, element).unwrap())
    }
}

/// The words a tooltip shows.
fn words(view: acacia_ui_mount::UITreeView<'_, '_>, node: Entity) -> String {
    if view.classes(node).iter().any(|class| class == "tooltip-text") {
        return text(view, node);
    }
    view.children(node).iter().map(|&child| words(view, child)).collect()
}

/// The text of `node` and everything inside it.
fn text(view: acacia_ui_mount::UITreeView<'_, '_>, node: Entity) -> String {
    let own = view.text(node).unwrap_or_default().to_owned();
    view.children(node)
        .iter()
        .fold(own, |words, &child| words + &text(view, child))
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.app.shutdown().unwrap();
    }
}

extern crate acacia_launcher_ui;

#[path = "launcher/framework.rs"]
mod framework;
#[path = "launcher/parity.rs"]
mod parity;

use acacia_app::App;
use acacia_core::Entity;
use acacia_launcher::{
    presentation::LauncherController, template_presets, GraphicsBackend, LauncherConfig,
    LauncherStore,
};
use acacia_launcher_ui::state::{FolderTarget, LauncherState};
use acacia_loader::{
    loader::{AssetLoader, LoadContext},
    Handle,
};
use acacia_runtime::NativeScriptHost;
use acacia_scripting_core::PendingScriptFields;
use acacia_ui::{
    CanvasScaleMode, CanvasScreenMatchMode, CompiledUiDocumentLoader, RenderMode, UICanvas,
    UiDocumentStore, UiPlugin,
};
use acacia_window::{WindowCommands, WindowInputFrames, WindowState, Windows, PRIMARY_WINDOW_ID};

fn document() -> acacia_ui::CompiledUiDocument {
    let markup = include_str!("../../../ui/launcher.html").replace(
        "<link rel=\"stylesheet\" href=\"launcher.css\">",
        &format!(
            "<style>{}</style>",
            include_str!("../../../ui/launcher.css")
        ),
    );
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap();
    let entry = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/launcher.html");
    let source = acacia_ui_compiler::source::resolve_ui_source(&entry, &markup).unwrap();
    let compiled =
        acacia_ui_compiler::compile_ui_source(entry.to_str().unwrap(), &source, &manifest).unwrap();
    CompiledUiDocumentLoader
        .load(
            &compiled.to_bytes(),
            &mut LoadContext::new(acacia_core::AssetId::new()),
        )
        .unwrap()
}

struct Fixture {
    app: App,
    canvas: Entity,
    directory: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let controller = LauncherController::new(
            LauncherStore::at(directory.path().join("user-data")),
            LauncherConfig {
                project_root: directory.path().join("projects"),
                ..Default::default()
            },
            None,
        );
        let mut app = App::new();
        app.world.register_event::<acacia_loader::AssetEvent>();
        app.add_plugin(UiPlugin);
        let primary = WindowState {
            width: 1120,
            height: 720,
            ..Default::default()
        };
        app.add_resource(Windows::from_primary(primary.clone()));
        app.add_resource(primary);
        app.add_resource(WindowCommands::default());
        app.add_resource(WindowInputFrames::default());
        app.add_resource(acacia_input::InputResource::new());
        app.add_resource(LauncherState::new(controller, template_presets().unwrap()));
        NativeScriptHost::expose_resource::<LauncherState>(&mut app).unwrap();
        NativeScriptHost::wire(&mut app).unwrap();
        PendingScriptFields::register(&mut app.world);
        let handle = Handle::new(acacia_core::AssetId::new());
        assert!(handle.set_loading());
        assert!(handle.set_loaded(document()));
        let canvas = app.world.spawn();
        app.world.add_component(
            canvas,
            UICanvas {
                document: handle,
                mode: RenderMode::ScreenSpaceOverlay,
                scale_mode: CanvasScaleMode::ConstantPixelSize,
                target_window: PRIMARY_WINDOW_ID,
                sort_order: 0,
                target_camera: None,
                world_placement: None,
                reference_resolution: [1120.0, 720.0],
                screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
                match_width_or_height: 0.5,
                pixels_per_unit: 100.0,
                world_size: [1.0, 1.0],
                depth_test: false,
                face_camera: false,
            },
        );
        let mut scripts = PendingScriptFields::default();
        scripts.insert_authored_fields_with_enabled(
            "acacia_launcher_ui::LauncherShell".into(),
            acacia_scripting_core::field_tlv::encode_fields(&[]),
            true,
        );
        app.world.add_component(canvas, scripts);
        NativeScriptHost::attach_authored(&mut app).unwrap();
        app.run_once();
        let mut fixture = Self {
            app,
            canvas,
            directory,
        };
        fixture.settle();
        fixture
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
            .document
            .clone();
        assert!(handle.reload_with(document()));
        self.app
            .world
            .send_event(acacia_loader::AssetEvent::Reloaded { id: handle.id() });
        self.settle();
    }

    fn element(&self, id: &str) -> acacia_ui_api::UiElementId {
        self.app
            .world
            .resource::<UiDocumentStore>()
            .get(self.canvas)
            .unwrap()
            .element_handle(id)
            .unwrap()
    }

    fn item(&self, view: &str, key: &str, id: &str) -> acacia_ui_api::UiElementId {
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(self.canvas).unwrap();
        document
            .collection_item_handle(
                document.element_handle(view).unwrap(),
                &acacia_ui::UiSelectionKey::Text(key.into()),
                id,
            )
            .unwrap()
    }

    /// The middle of a visible `element`.
    fn center(&self, element: acacia_ui_api::UiElementId) -> [f32; 2] {
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(self.canvas).unwrap();
        let rect =
            acacia_ui::presentation_element_rect(&self.app.world, document, element).unwrap();
        assert!(document.is_visible_at(document.resolve(element).unwrap()));
        assert!(
            rect.width.get() > 0.0 && rect.height.get() > 0.0,
            "{rect:?}"
        );
        [
            rect.x + rect.width.get() / 2.0,
            rect.y + rect.height.get() / 2.0,
        ]
    }

    /// The words of the tooltip shown while the pointer rests on the middle
    /// of `element`.
    fn hint(&mut self, element: acacia_ui_api::UiElementId) -> Option<String> {
        let point = self.center(element);
        let frames = self.app.world.resource_mut::<WindowInputFrames>();
        frames.begin_frame();
        frames.drive_pointer(PRIMARY_WINDOW_ID, point, &[]);
        self.app.update();
        self.app
            .world
            .resource_mut::<WindowInputFrames>()
            .begin_frame();
        self.settle();
        let store = self.app.world.resource::<UiDocumentStore>();
        let view = store.get(self.canvas).unwrap().view();
        let mut open = (0..view.len() as u32).filter(|&node| {
            view.is_open_popup(node) && view.classes(node).iter().any(|class| class == "tooltip")
        });
        let tooltip = open.next()?;
        assert_eq!(open.next(), None, "one tooltip at a time");
        Some(words(view, tooltip))
    }

    fn click(&mut self, element: acacia_ui_api::UiElementId) {
        let point = self.center(element);
        for buttons in [&["LeftButton"][..], &[][..]] {
            let frames = self.app.world.resource_mut::<WindowInputFrames>();
            frames.begin_frame();
            frames.drive_pointer(PRIMARY_WINDOW_ID, point, buttons);
            self.app.update();
        }
        self.app
            .world
            .resource_mut::<WindowInputFrames>()
            .begin_frame();
        self.settle();
    }

    fn text(&mut self, id: &str, value: &str) {
        let element = self.element(id);
        let source = {
            let store = self.app.world.resource_mut::<UiDocumentStore>();
            let document = store.get_mut(self.canvas).unwrap();
            acacia_ui::set_presentation_text(document, element, value).unwrap();
            acacia_ui::UiActionSource::new(document, document.resolve(element).unwrap())
        };
        let stream = self.app.world.resource_mut::<acacia_ui::UiActionStream>();
        stream.begin_frame();
        let value = stream.push_text(value).unwrap();
        assert!(stream.push(
            self.canvas,
            source,
            0,
            acacia_ui_api::UiActionKind::TextChanged,
            acacia_ui_api::UiActionModifiers::EMPTY,
            acacia_ui_api::UiActionPayload::new(acacia_ui_api::UiActionPayloadData::Text(value))
        ));
        self.settle();
    }

    fn selected_key(&self, id: &str) -> Option<acacia_ui::UiSelectionKey> {
        let store = self.app.world.resource::<UiDocumentStore>();
        acacia_ui::presentation_selected_key(store.get(self.canvas).unwrap(), self.element(id))
            .unwrap()
    }

    fn state(&self) -> impl std::ops::Deref<Target = LauncherState> + '_ {
        self.app.world.resource::<LauncherState>()
    }
}

/// The words a tooltip shows.
fn words(view: acacia_ui::MountedDom<'_>, node: u32) -> String {
    if view
        .classes(node)
        .iter()
        .any(|class| class == "tooltip-text")
    {
        return text(view, node);
    }
    view.children(node)
        .iter()
        .map(|&child| words(view, child))
        .collect()
}

/// The text of `node` and everything inside it.
fn text(view: acacia_ui::MountedDom<'_>, node: u32) -> String {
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

#[test]
fn pointer_creation_keeps_failed_drafts_and_selects_created_project() {
    let mut fixture = Fixture::new();
    fixture.click(fixture.element("new-project"));
    assert!(fixture.state().controller.wizard().open);
    let choices = fixture.state().controller.wizard().rows();
    fixture.text("project-name", "Invalid Name");
    fixture.click(fixture.element("create-project"));
    assert!(!fixture.state().create_error.is_empty());
    assert_eq!(fixture.state().project_name, "Invalid Name");
    assert_eq!(fixture.state().controller.wizard().rows(), choices);
    fixture.text("project-name", "new-project");
    fixture.click(fixture.element("create-project"));
    assert!(!fixture.state().controller.wizard().open);
    assert!(fixture.state().create_error.is_empty());
    let created = fixture.directory.path().join("projects/new-project");
    assert!(created.join("acacia.toml").is_file());
    assert_eq!(
        fixture.state().controller.selection().unwrap().path,
        created
    );
}

#[test]
fn collection_actions_use_project_identity_and_selection_cancels_removal() {
    let mut fixture = Fixture::new();
    let (first, second) = {
        let state = fixture.app.world.resource_mut::<LauncherState>();
        let first = state.controller.create("first").unwrap();
        let second = state.controller.create("second").unwrap();
        state.revision += 1;
        (first.path, second.path)
    };
    fixture.settle();
    fixture.click(fixture.item("projects", first.to_str().unwrap(), "project-card"));
    assert_eq!(fixture.state().controller.selection().unwrap().path, first);
    fixture.click(fixture.element("delete-project"));
    assert_eq!(
        fixture.state().controller.pending_removal().unwrap().path,
        first
    );
    fixture.click(fixture.item("projects", second.to_str().unwrap(), "project-card"));
    assert!(fixture.state().controller.pending_removal().is_none());
    assert_eq!(fixture.state().controller.selection().unwrap().path, second);
    assert!(first.is_dir() && second.is_dir());
}

#[test]
fn folder_picker_result_updates_the_authored_form_and_survives_document_reload() {
    let mut fixture = Fixture::new();
    fixture.click(fixture.element("browse-external"));
    assert!(matches!(
        fixture.state().folder_request,
        Some(FolderTarget::External)
    ));
    assert!(fixture.state().folder_open);
    let external = fixture.directory.path().join("external");
    fixture
        .app
        .world
        .resource_mut::<LauncherState>()
        .folder_result(FolderTarget::External, Some(external.clone()));
    fixture.settle();
    fixture.reload_document();
    let store = fixture.app.world.resource::<UiDocumentStore>();
    assert_eq!(
        acacia_ui::presentation_text(
            store.get(fixture.canvas).unwrap(),
            fixture.element("external-path")
        )
        .unwrap(),
        external.to_str().unwrap()
    );
    assert!(!fixture.state().folder_open);
}

#[test]
fn filtered_package_actions_keep_their_package_key() {
    let mut fixture = Fixture::new();
    fixture.click(fixture.element("new-project"));
    let row = fixture
        .state()
        .controller
        .wizard()
        .rows()
        .into_iter()
        .find(|row| !row.is_header && row.editable && !row.requested && !row.action.is_empty())
        .unwrap();
    fixture.text("package-filter", &row.id);
    fixture.click(fixture.item("packages", &row.id, "package-toggle"));
    assert!(
        fixture
            .state()
            .controller
            .wizard()
            .rows()
            .iter()
            .find(|current| current.id == row.id)
            .unwrap()
            .requested
    );
    assert_eq!(fixture.state().controller.wizard().filter, row.id);
}

/// Slint's icon buttons say what they do while the pointer rests on them, and
/// a package card's button says whether it adds or removes its package.
#[test]
fn icon_buttons_say_what_they_do() {
    let mut fixture = Fixture::new();
    for (id, words) in [
        ("refresh", "Refresh project list"),
        ("browse-root", "Browse for folder"),
        ("browse-external", "Browse for folder"),
    ] {
        assert_eq!(
            fixture.hint(fixture.element(id)).as_deref(),
            Some(words),
            "{id}"
        );
    }
    let project = {
        let state = fixture.app.world.resource_mut::<LauncherState>();
        let project = state.controller.create("first").unwrap();
        state.revision += 1;
        project.path
    };
    fixture.settle();
    fixture.click(fixture.item("projects", project.to_str().unwrap(), "project-card"));
    for (id, words) in [
        ("reveal", "Reveal in Finder"),
        ("delete-project", "Delete project"),
    ] {
        assert_eq!(
            fixture.hint(fixture.element(id)).as_deref(),
            Some(words),
            "{id}"
        );
    }
    fixture.click(fixture.element("new-project"));
    let row = fixture
        .state()
        .controller
        .wizard()
        .rows()
        .into_iter()
        .find(|row| !row.is_header && row.editable && row.action == "Add")
        .unwrap();
    fixture.text("package-filter", &row.id);
    let toggle = fixture.item("packages", &row.id, "package-toggle");
    assert_eq!(fixture.hint(toggle).as_deref(), Some("Add package"));
    fixture.click(toggle);
    assert_eq!(fixture.hint(toggle).as_deref(), Some("Remove package"));
}

#[test]
fn the_graphics_select_starts_native_and_keeps_the_chosen_backend() {
    let mut fixture = Fixture::new();
    let native = if cfg!(target_os = "macos") {
        "Metal"
    } else {
        "Vulkan"
    };
    {
        let store = fixture.app.world.resource::<UiDocumentStore>();
        let launcher = store.get(fixture.canvas).unwrap();
        for (id, label) in [("graphics-native", native), ("graphics-wgpu", "wgpu")] {
            assert_eq!(
                acacia_ui::presentation_text(launcher, fixture.element(id)).unwrap(),
                label
            );
        }
    }
    assert_eq!(
        fixture.selected_key("graphics-backend"),
        Some(acacia_ui::UiSelectionKey::Text("native".into()))
    );

    fixture.click(fixture.element("graphics-backend"));
    fixture.click(fixture.element("graphics-wgpu"));

    assert_eq!(
        fixture.state().controller.graphics_backend(),
        GraphicsBackend::Wgpu
    );
    assert_eq!(
        fixture.selected_key("graphics-backend"),
        Some(acacia_ui::UiSelectionKey::Text("wgpu".into()))
    );
    let saved = LauncherStore::at(fixture.directory.path().join("user-data"))
        .load_config()
        .unwrap();
    assert_eq!(saved.graphics_backend, GraphicsBackend::Wgpu);

    // The select shows the controller's choice, not only the last click.
    {
        let state = fixture.app.world.resource_mut::<LauncherState>();
        state
            .controller
            .change_graphics_backend(GraphicsBackend::Native)
            .unwrap();
        state.revision += 1;
    }
    fixture.settle();
    assert_eq!(
        fixture.selected_key("graphics-backend"),
        Some(acacia_ui::UiSelectionKey::Text("native".into()))
    );
}

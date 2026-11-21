//! The editor shell in process, through the headless editor driver, drawing
//! into an offscreen frame target on the GPU.

use std::path::Path;

use acacia_app::App;
use acacia_core::Entity;
use acacia_editor::dock::controller::DockState;
use acacia_editor::recent::LauncherService;
use acacia_editor::session::EditorSession;
use acacia_editor::state::{NewNodeParent, NodeDimension};
use acacia_editor_host::session_thread::SessionThread;
use acacia_gpu::GpuDevice;
use acacia_render::{FrameTargetDescriptor, RenderPipeline};
use acacia_ui::{UiDocumentStore, UiElementId};

use crate::support;

#[cfg_attr(test, allow(dead_code))]
#[path = "../editor_fixture/mod.rs"]
mod fixture;

#[cfg_attr(test, allow(dead_code))]
pub fn prepare(destination: &Path, project: Option<&Path>) -> Result<(), String> {
    if std::env::var_os("ACACIA_BENCH_RUN").is_some()
        || !destination.is_absolute()
        || destination.exists()
    {
        return Err("editor-perf preparation requires a fresh absolute directory".into());
    }
    std::fs::create_dir_all(destination).map_err(|error| error.to_string())?;
    support::prepare_document(destination)?;
    let kind = if let Some(source) = project {
        fixture::stage_project(source, &destination.join("project"))?;
        "project"
    } else {
        let session = fixture_session();
        let world = session.to_node_file().map_err(|error| error.to_string())?;
        std::fs::write(
            destination.join("world.acacianode"),
            acacia_node::binary::write_binary(&world).map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
        std::fs::write(
            destination.join("manifest.json"),
            serde_json::to_vec(
                session
                    .component_manifest()
                    .ok_or("fixture component manifest missing")?,
            )
            .map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
        "fixture"
    };
    std::fs::write(destination.join("fixture-kind"), kind).map_err(|error| error.to_string())
}

#[cfg_attr(test, allow(dead_code))]
pub fn prepared_project(directory: &Path) -> Result<Option<std::path::PathBuf>, String> {
    if !directory.is_absolute() || !directory.join("editor.acaciaui").is_file() {
        return Err("editor-perf requires the prepared absolute fixture directory".into());
    }
    match std::fs::read_to_string(directory.join("fixture-kind"))
        .map_err(|error| error.to_string())?
        .as_str()
    {
        "fixture"
            if directory.join("world.acacianode").is_file()
                && directory.join("manifest.json").is_file() =>
        {
            Ok(None)
        }
        "project" => {
            let project = directory.join("project");
            fixture::require_project(&project)?;
            Ok(Some(project))
        }
        _ => Err("editor-perf fixture is incomplete or invalid".into()),
    }
}

/// The offscreen target's size, the size of the driver's window.
pub const WIDTH: u32 = 1280;
pub const HEIGHT: u32 = 720;

/// The fixture world's nodes besides the inspected one: more rows than the
/// Hierarchy shows, so it has somewhere to scroll.
const FIXTURE_NODES: usize = 200;

/// The fields of the fixture's component: more rows than the Inspector
/// shows, so it has somewhere to scroll.
const FIXTURE_FIELDS: usize = 40;

/// The node the fixture selects, which the Inspector shows.
pub const INSPECTED: &str = "Inspected";

pub struct Rig {
    pub app: App,
    pub thread: SessionThread,
    pub canvas: Entity,
    /// The folder of the editor's own recent projects file, which stays
    /// empty.
    _recents: tempfile::TempDir,
}

impl Rig {
    /// The editor over `project`, or over the fixture world when there is
    /// none, drawing with `gpu`.
    ///
    /// The editor reads its recent projects, which the File menu lists,
    /// from the user state on the machine. The rig gives it a file of its
    /// own instead, so what the shell does is the same on every machine.
    pub fn open(project: Option<&Path>, gpu: &GpuDevice) -> Self {
        let recents = tempfile::tempdir().expect("a folder for the editor's recent projects");
        let launcher =
            LauncherService::with_recents_path(recents.path().join("recent-projects.toml"));
        let session = match project {
            Some(root) => project_session(root),
            None => fixture_session(),
        }
        .with_launcher(launcher);
        let thread = support::service_thread(session, DockState::new());
        let gpu = gpu.clone();
        let (app, thread, canvas) =
            support::fixture_with(thread, move |app| install_offscreen(app, gpu));
        Self {
            app,
            thread,
            canvas,
            _recents: recents,
        }
    }

    pub fn close(mut self) {
        self.app.shutdown().expect("the editor app shuts down");
        self.thread.stop().expect("the session thread stops");
    }

    /// The shell element `id`, if the shell has one.
    pub fn element(&self, id: &str) -> Option<UiElementId> {
        let store = self.app.world.resource::<UiDocumentStore>();
        store.get(self.canvas)?.element_handle(id)
    }

    /// The center of `element`, where a pointer aims at it.
    pub fn center(&self, element: UiElementId) -> [f32; 2] {
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(self.canvas).expect("the shell is mounted");
        let rect = acacia_ui::presentation_element_rect(&self.app.world, document, element)
            .expect("a shell element has a box");
        [
            rect.x + rect.width.get() / 2.0,
            rect.y + rect.height.get() / 2.0,
        ]
    }

    /// The center of the shell element `id`.
    pub fn point(&self, id: &str) -> [f32; 2] {
        let element = self
            .element(id)
            .unwrap_or_else(|| panic!("the editor shell has no `{id}`"));
        self.center(element)
    }
}

/// Draw the shell as the window backend does, into an offscreen frame
/// target instead of a surface: the editor's shader library, the render
/// pipeline, and the UI overlay on the pipeline's output.
fn install_offscreen(app: &mut App, gpu: GpuDevice) {
    acacia_gpu::GpuPlugin::insert_device(app, gpu.clone());
    if app
        .world
        .get_resource::<acacia_loader::AssetServer>()
        .is_none()
    {
        app.add_resource(acacia_loader::AssetServer::new());
    }
    app.add_plugin(acacia_shader::ShaderPlugin::new(
        acacia_editor_host::editor_shaders::editor_shader_library(),
    ));
    app.add_plugin(acacia_render::RenderCorePlugin);
    if app.world.get_resource::<RenderPipeline>().is_none() {
        app.add_resource(RenderPipeline::new());
    }
    app.add_exclusive_system(
        acacia_ecs::Phase::Render,
        acacia_render::render_pipeline_system,
    );
    app.add_plugin(acacia_ui::UiPlugin::with_overlay_target(
        acacia_render::FRAME_TARGET_GRAPH_OUTPUT,
    ));
    let target = FrameTargetDescriptor::game_view(WIDTH, HEIGHT)
        .with_debug_readback()
        .create(&gpu, app.world.resource_mut::<acacia_gpu::TextureStore>());
    app.add_resource(target);
}

/// An editor over a world of [`FIXTURE_NODES`] nodes and one more,
/// [`INSPECTED`], selected, whose component has [`FIXTURE_FIELDS`] fields.
fn fixture_session() -> EditorSession {
    if std::env::var_os("ACACIA_BENCH_RUN").is_some() {
        let directory = std::path::PathBuf::from(
            std::env::var_os("ACACIA_BENCH_FIXTURE")
                .expect("the registry provides the prepared editor-perf fixture"),
        );
        let manifest = serde_json::from_slice(
            &std::fs::read(directory.join("manifest.json"))
                .expect("read the prepared fixture component manifest"),
        )
        .expect("decode the prepared fixture component manifest");
        let world = acacia_node::binary::read_binary(
            &std::fs::read(directory.join("world.acacianode"))
                .expect("read the prepared fixture world"),
        )
        .expect("decode the prepared fixture world");
        let mut state = acacia_editor::state::EditorState::default();
        state.set_component_manifest(manifest);
        state
            .load_world_document("assets/worlds/untitled.acacia", world)
            .expect("load the prepared fixture world");
        let mut session = EditorSession::from_state(state).with_settings_categories(
            acacia_editor_host::project_init::project_settings_categories(),
        );
        session.set_component_manifest_resolver(
            acacia_editor_manifest::build_project_component_manifest,
        );
        let inspected = session
            .snapshot()
            .nodes
            .iter()
            .find(|node| node.name == INSPECTED)
            .expect("the prepared fixture contains its inspected node")
            .id
            .clone();
        assert!(session.select_node(&inspected).is_success());
        return session;
    }
    use acacia_api_desc::{
        ComponentCategory, ComponentClassification, ComponentDimension, DescriptorKey, FieldType,
    };
    let (_, mut session) =
        acacia_editor_host::project_init::empty_editor().expect("the editor starts empty");
    let mut component = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.perf.Tuning").expect("a valid descriptor key"),
        "Tuning",
        "Tuning",
        ComponentCategory::Custom("perf".into()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    for index in 0..FIXTURE_FIELDS {
        let ty = match index % 4 {
            0 => FieldType::F32,
            1 => FieldType::Vec3,
            2 => FieldType::Bool,
            _ => FieldType::Vec2,
        };
        let key = format!("field_{index:02}");
        component.fields.push(acacia_api_desc::field_descriptor!(
            key.as_str(),
            key.as_str(),
            ty
        ));
    }
    let mut manifest = session
        .component_manifest()
        .cloned()
        .unwrap_or_else(acacia_api_manifest::DescriptorManifest::new);
    manifest.components.push(component);
    session.set_component_manifest(manifest);
    assert!(session.new_world(None).is_success(), "a new world opens");
    for index in 0..FIXTURE_NODES {
        create_node(&mut session, &format!("Node {index:03}"));
    }
    let inspected = create_node(&mut session, INSPECTED);
    let result = session.attach_component_to_node(&inspected, "Tuning");
    assert!(result.is_success(), "{result:?}");
    assert!(session.select_node(&inspected).is_success());
    session
}

fn create_node(session: &mut EditorSession, name: &str) -> String {
    let (result, id) = session.create_node_with_options(
        Some(name),
        NewNodeParent::TopLevel,
        None,
        NodeDimension::D3,
    );
    assert!(result.is_success(), "{name}: {result:?}");
    id.expect("a created node has an id")
}

/// An editor over the project at `root`, opened in place, with its first 3D
/// node, or else its first node, selected for the Inspector to show.
fn project_session(root: &Path) -> EditorSession {
    let (_, mut session) = acacia_editor_host::project_init::open_project(root)
        .unwrap_or_else(|error| panic!("{error}"));
    let nodes = &session.snapshot().nodes;
    let first = nodes
        .iter()
        .find(|node| node.dimension == NodeDimension::D3)
        .or_else(|| nodes.first())
        .map(|node| node.id.clone());
    if let Some(node) = first {
        assert!(session.select_node(&node).is_success());
    }
    session
}

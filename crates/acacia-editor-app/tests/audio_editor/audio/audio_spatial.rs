//! Spatial audio inspectors and gizmos in the running editor.

use acacia_editor_host::world_view::factory::create_headless_world_view;
#[path = "audio_spatial/emitters.rs"]
mod emitters;
#[path = "audio_spatial/materials.rs"]
mod materials;
#[path = "audio_spatial/panel.rs"]
mod panel;
#[path = "audio_spatial/paths.rs"]
mod paths;
#[path = "audio_spatial/played.rs"]
mod played;
#[path = "audio_spatial/reflections.rs"]
mod reflections;
#[path = "audio_spatial/rooms.rs"]
mod rooms;
#[path = "audio_spatial/sources.rs"]
mod sources;

use std::sync::{Arc, Mutex};

use acacia_editor::{
    presentation::{
        asset_structure::AssetStructurePanel,
        inspector::{InspectorPanel, InspectorRow},
    },
    session::{EditorSession, InspectorFieldEdit},
    state::{EditorPanelSnapshot, EditorState, NodeDimension},
};
use acacia_editor_host::{
    editor_services::{EditorServiceInputs, EditorServices},
    managed_editor::fixture::managed_editor_dir,
    render_coordinator::VIEWPORT_SINGLE_FRAME_REQUEST,
    test_support::world_view::TestWorldView,
    viewport_input::{WorldPointer, WorldPointerPhase},
    world_view::geometry::tool_shape_wireframe,
};
use acacia_editor_protocol::viewport::{ToolDrawOutput, ToolHandle, ToolHandleKind, ToolModifiers, ToolShape};
use acacia_editor_rs::{LinkedEditorSession, LinkedEditors, native::HostRequest};
use serde_json::Value;

use crate::*;

const TOOL: &str = "acacia-audio.spatial";

type Vec3 = [f32; 3];

/// A world point and the viewing direction from which the test camera looks at it.
#[derive(Clone, Copy, Debug, Default)]
struct Aimed {
    point: Vec3,
    view_dir: Vec3,
}

/// View down +Z onto `point`.
fn along_z(point: Vec3) -> Aimed {
    Aimed {
        point,
        view_dir: [0.0, 0.0, 1.0],
    }
}

/// View down +Y onto `point`.
fn along_y(point: Vec3) -> Aimed {
    Aimed {
        point,
        view_dir: [0.0, 1.0, 0.0],
    }
}

/// One line the tool drew.
#[derive(Clone, Copy, Debug, serde::Deserialize)]
struct Line {
    from: Vec3,
    to: Vec3,
    color: [f32; 4],
}

type CameraOverride = (glam::Vec3, glam::Vec3, glam::Vec3, f32, f32);

#[derive(Default)]
struct Aim {
    camera: Arc<Mutex<Option<CameraOverride>>>,
    drawn: Mutex<Vec<Line>>,
    handles: Mutex<Vec<ToolHandle>>,
}

/// The linked package editors, between the editor and its tool. This test
/// binary's viewport has no GPU pass to draw lines, so we record the shapes
/// and declarative handles returned by `drawTool`; handle hit-testing and drag
/// math run in the real editor host against the aimed test viewport camera.
struct AimedEditors {
    linked: LinkedEditorSession,
    aim: Arc<Aim>,
}

impl LinkedEditors for AimedEditors {
    fn plugins(&self) -> std::collections::BTreeSet<&'static str> {
        self.linked.plugins()
    }

    fn declarations(
        &self,
        plugins: &std::collections::BTreeSet<String>,
    ) -> Result<Value, acacia_editor_rs::LinkedEditorError> {
        self.linked.declarations(plugins)
    }

    fn initialize(
        &self,
        plugins: &std::collections::BTreeSet<String>,
        project: Option<&std::path::Path>,
        state: &Value,
        reason: acacia_editor_rs::CodeLoadReason,
        host: Box<dyn Fn(HostRequest) -> Result<Value, acacia_editor_protocol::EditorHostError>>,
    ) -> Result<Value, acacia_editor_rs::LinkedEditorError> {
        self.linked.initialize(plugins, project, state, reason, host)
    }

    fn is_running(&self) -> bool {
        self.linked.is_running()
    }

    fn call(&self, operation: &str, arguments: &Value) -> Result<Value, acacia_editor_rs::LinkedEditorError> {
        let result = self.linked.call(operation, arguments)?;
        if operation == "drawTool" {
            let output: ToolDrawOutput = serde_json::from_value(result.clone()).map_err(|error| {
                acacia_editor_rs::LinkedEditorError::EditorSession(
                    acacia_editor_rs::EditorSessionError::DecodeArguments(error),
                )
            })?;
            let shapes = output.shapes;
            let mut lines = Vec::new();
            for shape in &shapes {
                let color = match *shape {
                    ToolShape::Line { color, .. }
                    | ToolShape::WireBox { color, .. }
                    | ToolShape::WireSphere { color, .. }
                    | ToolShape::WireDisc { color, .. } => color,
                    _ => continue,
                };
                tool_shape_wireframe(shape, &mut |from, to| {
                    lines.push(Line {
                        from: from.to_array(),
                        to: to.to_array(),
                        color,
                    });
                });
            }
            *self.aim.drawn.lock().unwrap() = lines;
            *self.aim.handles.lock().unwrap() = output.handles;
        }
        Ok(result)
    }

    fn package_asset(
        &self,
        plugins: &std::collections::BTreeSet<String>,
        uri: &str,
    ) -> Result<&'static [u8], acacia_editor_rs::PackageAssetError> {
        self.linked.package_asset(plugins, uri)
    }

    fn shutdown(&self, reason: acacia_editor_rs::CodeUnloadReason) -> Value {
        self.linked.shutdown(reason)
    }
}

/// A new 3D node at the root holding `components` with their initial field
/// values, in the text the Inspector takes.
fn place_with(
    session: &mut EditorSession,
    name: &str,
    position: Vec3,
    components: &[(&str, &[(&str, &str)])],
) -> String {
    assert!(session.clear_selection().is_success());
    let keys: Vec<&str> = components.iter().map(|(component, _)| *component).collect();
    let (created, node) = session.create_node_with_preset(name, &keys, NodeDimension::D3);
    assert!(created.is_success(), "{created:?}");
    let node = node.unwrap();
    assert!(
        session
            .set_node_transform_3d(&node, position, [0.0, 0.0, 0.0, 1.0], [1.0; 3])
            .is_success()
    );
    for (component, fields) in components {
        for (field, value) in *fields {
            let set = session.set_node_component_field(&node, component, field, value);
            assert!(set.is_success(), "{component}.{field}: {set:?}");
        }
    }
    node
}

/// A new 3D node at the root holding `component` with `fields`, in the text
/// the Inspector takes.
fn place(session: &mut EditorSession, name: &str, component: &str, position: Vec3, fields: &[(&str, &str)]) -> String {
    place_with(session, name, position, &[(component, fields)])
}

/// The spatial components, as an editor that links the audio package has them.
fn audio_manifest() -> acacia_api_manifest::DescriptorManifest {
    use acacia_audio::spatial::rooms::descriptors::{
        register_audio_portal_descriptor, register_audio_room_descriptor, register_audio_surface_descriptor,
        register_multi_position_emitter_descriptor,
    };
    use acacia_audio::{register_audio_listener_3d_descriptor, register_audio_source_3d_descriptor};
    let mut world = acacia_ecs::World::new();
    acacia_zone::engine::install_zones(&mut world);
    let mut registry = acacia_node::NodeComponentRegistry::new();
    acacia_zone::engine::register_zone_3d_descriptor(&mut registry);
    register_audio_source_3d_descriptor(&mut registry);
    register_audio_listener_3d_descriptor(&mut registry);
    register_audio_room_descriptor(&mut registry);
    register_audio_portal_descriptor(&mut registry);
    register_audio_surface_descriptor(&mut registry);
    register_multi_position_emitter_descriptor(&mut registry);
    let mut manifest = acacia_api_manifest::DescriptorManifest::new();
    manifest.components = registry
        .descriptors()
        .map(|descriptor| {
            // What the product's manifest builder harvests: a node made in the
            // editor is stored with what the registered defaults hold.
            let mut component = descriptor.component_descriptor.clone();
            component.enableable = world.component_is_enableable(descriptor.type_id);
            let defaults = descriptor.default_fn.as_ref().expect("a default factory");
            let defaults = serde_json::to_value(defaults().unwrap()).unwrap();
            for field in &mut component.fields {
                field.default_value = defaults.get(&field.name).cloned().map(acacia_api_desc::DescriptorValue);
            }
            component
        })
        .collect();
    manifest
}

/// An editor running the audio package's editor, on a world `prepare` built.
struct Spatial {
    app: App,
    thread: SessionThread,
    aim: Arc<Aim>,
    _project: tempfile::TempDir,
}

impl Spatial {
    fn open(prepare: impl FnOnce(&mut EditorSession)) -> Self {
        crate::initialize_editor_registry();
        let _managed_editor = managed_editor_dir();
        let project = tempfile::tempdir().unwrap();
        std::fs::write(
            project.path().join("spatial.acaprj"),
            "[project]\nversion = \"0.1.0\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = [\"acacia-ui\", \"acacia-audio\"]\n",
        )
        .unwrap();
        let mut editor = EditorState::default();
        editor.set_project("Spatial", project.path().display().to_string(), "Loaded");
        Self::start(project, EditorSession::from_state(editor), prepare)
    }

    /// On a project of the audio documents and what `write` adds, imported.
    fn on_project(write: impl FnOnce(&std::path::Path), prepare: impl FnOnce(&mut EditorSession)) -> Self {
        // Opening the project reads the editors the registry holds.
        crate::initialize_editor_registry();
        let _managed_editor = managed_editor_dir();
        let project = tempfile::tempdir().unwrap();
        crate::audio_documents::write_documents(project.path());
        write(project.path());
        crate::audio_documents::import_project(project.path());
        let (_, session) = acacia_editor_host::project_init::open_project(project.path()).unwrap();
        Self::start(project, session, prepare)
    }

    fn start(project: tempfile::TempDir, mut session: EditorSession, prepare: impl FnOnce(&mut EditorSession)) -> Self {
        session.set_component_manifest(audio_manifest());
        assert!(session.new_world(None).is_success());
        prepare(&mut session);
        let aim = Arc::new(Aim::default());
        let editors = Arc::clone(&aim);
        let camera_override = Arc::clone(&aim.camera);
        let thread = SessionThread::spawn_services(move || {
            let (_, logs) = acacia_console::LogCollector::channel();
            EditorServices::new(EditorServiceInputs {
                session: std::rc::Rc::new(std::cell::RefCell::new(session)),
                managed_editor: Default::default(),
                dock: acacia_editor::dock::controller::DockState::new(),
                world_views: Some(acacia_editor_host::world_view::WorldViews {
                    viewport: Box::new(TestWorldView::new(512, 512).with_camera_override(camera_override)),
                    asset_preview: create_headless_world_view(1, 1),
                    game_view: create_headless_world_view(1, 1),
                    thumbnails: create_headless_world_view(1, 1),
                }),
                logs,
            })
            .map(|services| {
                services.with_linked_editors(std::rc::Rc::new(AimedEditors {
                    linked: LinkedEditorSession::default(),
                    aim: editors,
                }))
            })
            .map_err(Into::into)
        })
        .unwrap();
        let (mut app, thread, _) = fixture_from(thread);
        thread
            .handle()
            .with_services(|services| {
                services
                    .reload_extensions(None)
                    .map(|_| ())
                    .map_err(|error| error.to_string())
            })
            .unwrap()
            .unwrap();
        run_until_idle(&mut app);
        Self {
            app,
            thread,
            aim,
            _project: project,
        }
    }

    fn stop(mut self) {
        self.app.shutdown().unwrap();
        self.thread.stop().unwrap();
    }

    fn session<T: Send + 'static>(&self, job: impl FnOnce(&mut EditorSession) -> T + Send + 'static) -> T {
        self.thread
            .handle()
            .with_services(move |services| job(&mut services.session().borrow_mut()))
            .unwrap()
    }

    fn snapshot(&self) -> EditorPanelSnapshot {
        self.session(|session| session.snapshot())
    }

    /// Select `node` with the spatial tool active.
    fn select(&self, node: &str) {
        let node = node.to_owned();
        self.thread
            .handle()
            .with_services(move |services| {
                services.session().borrow_mut().select_node(&node);
                let activated = services.activate_tool(TOOL);
                assert!(activated.is_success(), "{activated:?}");
                services.sync_active_tool();
            })
            .unwrap();
    }

    /// Aim the headless viewport camera to frame both `from` and `to` along `from.view_dir`.
    fn aim_camera(&self, from: Aimed, to: Aimed) {
        let a = glam::Vec3::from_array(from.point);
        let b = glam::Vec3::from_array(to.point);
        let target = b;
        let dir = glam::Vec3::from_array(from.view_dir).normalize();
        let span = a.distance(b);
        let dist = if span > 32.0 {
            128.0
        } else if span > 16.0 {
            64.0
        } else {
            32.0
        };
        let eye = target - dir * dist;
        let up = if dir.y.abs() > 0.9 {
            glam::Vec3::Z
        } else {
            glam::Vec3::Y
        };
        *self.aim.camera.lock().unwrap() = Some((eye, target, up, std::f32::consts::FRAC_PI_2, dist * 4.0));
    }

    fn pointer(&self, phase: WorldPointerPhase, at: Aimed) {
        let world = glam::Vec3::from_array(at.point);
        self.thread
            .handle()
            .with_services(move |services| {
                let pt = services
                    .render()
                    .viewport_world_to_screen(world)
                    .expect("aimed world point must project onto viewport");
                services.world_pointer(WorldPointer {
                    phase,
                    button: "left",
                    modifiers: ToolModifiers::default(),
                    position: pt,
                    buffer_position: pt,
                });
            })
            .unwrap();
    }

    fn node(&self, name: &str) -> String {
        let snapshot = self.snapshot();
        let node = snapshot.nodes.iter().find(|node| node.name == name);
        node.unwrap_or_else(|| panic!("no node named {name}")).id.clone()
    }

    /// One gesture on a declarative handle of `gizmo`: the row updates live
    /// during the drag inside the host's drag undo scope, one undo step
    /// restores the component and redo gives it back. Typing what the row then
    /// shows into the row of `typed`, a node that was alike, leaves the two
    /// alike. The row is returned as the gesture left it.
    fn gesture_matches_typing(
        &self,
        component: &str,
        field: &str,
        [gizmo, typed]: [&str; 2],
        from: Aimed,
        to: Aimed,
    ) -> InspectorRow {
        self.select(gizmo);
        self.aim_camera(from, to);
        let before = self.row(component, field);
        let stored = self.stored(gizmo, component);
        self.pointer(WorldPointerPhase::Down, from);
        self.pointer(WorldPointerPhase::Move, to);
        assert_ne!(
            self.row(component, field).value,
            before.value,
            "{field}: a declarative handle drag updates live inside the host undo scope"
        );
        self.pointer(WorldPointerPhase::Up, to);
        let dragged = self.row(component, field);
        assert_ne!(dragged.value, before.value, "{field}: the gesture wrote");

        self.undo();
        assert_eq!(
            self.stored(gizmo, component),
            stored,
            "{field}: one undo restores the gesture"
        );
        self.redo();
        assert_eq!(self.row(component, field).value, dragged.value, "{field}: redo");

        self.select(typed);
        if dragged.editor_kind == "vec3" {
            let channels = [&dragged.value_x, &dragged.value_y, &dragged.value_z];
            for (index, value) in channels.into_iter().enumerate() {
                self.type_channel(component, field, index, value);
            }
        } else {
            self.type_value(component, field, &dragged.value);
        }
        assert_eq!(
            self.stored(typed, component),
            self.stored(gizmo, component),
            "{field}: the gizmo and the row store one value"
        );
        dragged
    }

    /// Press on `from`, drag to `to`, and release there.
    fn gesture(&self, from: Aimed, to: Aimed) {
        self.aim_camera(from, to);
        self.pointer(WorldPointerPhase::Down, from);
        self.pointer(WorldPointerPhase::Move, to);
        self.pointer(WorldPointerPhase::Up, to);
    }

    /// The lines the tool draws for the frame the viewport renders next.
    fn drawn(&self) -> Vec<Line> {
        self.thread
            .handle()
            .with_services(|services| {
                services.render().request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
                services.draw_extension_tool();
            })
            .unwrap();
        self.aim.drawn.lock().unwrap().clone()
    }

    /// The declarative handles the tool emits for the next frame.
    fn handles(&self) -> Vec<ToolHandle> {
        self.thread
            .handle()
            .with_services(|services| {
                services.render().request_viewport(VIEWPORT_SINGLE_FRAME_REQUEST);
                services.draw_extension_tool();
            })
            .unwrap();
        self.aim.handles.lock().unwrap().clone()
    }

    /// The Inspector's row for `field` of the selected node's `component`.
    fn row(&self, component: &str, field: &str) -> InspectorRow {
        let snapshot = self.snapshot();
        let panel = InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot));
        let rows = panel.rows;
        rows.iter()
            .find(|row| row.component == component && row.field_key == field)
            .cloned()
            .unwrap_or_else(|| {
                let shown: Vec<_> = rows
                    .iter()
                    .map(|row| (&row.component, &row.field_key, &row.value))
                    .collect();
                panic!("no row for {component}.{field}: {shown:?}")
            })
    }

    /// Commit `value` in the row, the way typing it does.
    fn type_value(&self, component: &str, field: &str, value: &str) {
        let stamp = self.row(component, field).stamp;
        let value = value.to_owned();
        let edited =
            self.session(move |session| session.edit_inspector_field(&stamp, InspectorFieldEdit::Value(&value)));
        assert!(edited.is_success(), "{edited:?}");
    }

    /// Commit `value` in one channel of a vector's row.
    fn type_channel(&self, component: &str, field: &str, index: usize, value: &str) {
        let stamp = self.row(component, field).stamp;
        let value = value.to_owned();
        let edited = self.session(move |session| {
            session.edit_inspector_field(&stamp, InspectorFieldEdit::Channel { index, value: &value })
        });
        assert!(edited.is_success(), "{edited:?}");
    }

    fn undo(&self) {
        let undone = self.session(|session| session.undo());
        assert!(undone.is_success(), "{undone:?}");
    }

    fn redo(&self) {
        let redone = self.session(|session| session.redo());
        assert!(redone.is_success(), "{redone:?}");
    }

    /// The component's whole stored table on `node`, as text.
    fn stored(&self, node: &str, component: &str) -> String {
        let snapshot = self.snapshot();
        let node = snapshot.nodes.iter().find(|candidate| candidate.id == node).unwrap();
        format!("{:?}", node.components[component])
    }
}

fn distance(a: Vec3, b: Vec3) -> f32 {
    a.iter().zip(b).map(|(a, b)| (a - b) * (a - b)).sum::<f32>().sqrt()
}

/// Whether the lines include a whole ring `radius` from `center`.
fn draws_sphere(lines: &[Line], center: Vec3, radius: f32) -> bool {
    lines
        .iter()
        .filter(|line| {
            (distance(line.from, center) - radius).abs() < 1e-3 && (distance(line.to, center) - radius).abs() < 1e-3
        })
        .count()
        >= 48
}

/// Whether the lines reach every corner of a box of `half` around `center`.
fn draws_box(lines: &[Line], [x, y, z]: Vec3, [hx, hy, hz]: Vec3) -> bool {
    [-1.0, 1.0].iter().all(|sx| {
        [-1.0, 1.0].iter().all(|sy| {
            [-1.0, 1.0].iter().all(|sz| {
                let corner = [x + sx * hx, y + sy * hy, z + sz * hz];
                lines
                    .iter()
                    .any(|line| distance(line.from, corner) < 1e-3 || distance(line.to, corner) < 1e-3)
            })
        })
    })
}

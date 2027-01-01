use acacia_core::Vector3;
use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;

use acacia_ecs::Transform3D;
use acacia_editor_play::{LiveNodeEdit, PlayModeBackend, PlaySessionStart};
use acacia_editor_runtime::{ControlledClock, RuntimePlayBackend};
use acacia_node::NodeFile;
use acacia_script_rs::script::{Awake, ScriptCtx, Start, Update, script};

fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|_| {});
}

#[script]
#[derive(Clone, Default)]
struct Viewport {
    #[field]
    width: f32,
    ticks: u32,
    awake: bool,
    started: bool,
}

impl Awake for Viewport {
    fn awake(&mut self, _cx: &mut ScriptCtx) {
        self.awake = true;
    }
}

impl Start for Viewport {
    fn start(&mut self, _cx: &mut ScriptCtx) {
        self.started = true;
    }
}

impl Update for Viewport {
    fn update(&mut self, cx: &mut ScriptCtx) {
        self.ticks += 1;
        cx.get_mut::<acacia_ecs::Name>().unwrap().0 = format!("awake={} start={}", self.awake, self.started);
        let transform = cx.get_mut::<Transform3D>().unwrap();
        let pos = transform.local_position();
        transform.set_local_position(Vector3::new(self.width, self.ticks as f32, pos.z));
    }
}

#[test]
fn native_scene_runs_awake_start_and_first_update_after_loading() {
    let (_project, _world, mut backend) = fixture();
    let name = backend.snapshot().unwrap().nodes[0].name.clone();
    backend.exit().unwrap();
    assert_eq!(name.as_ref(), "awake=true start=true");
}

fn fixture() -> (tempfile::TempDir, NodeFile, RuntimePlayBackend) {
    initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join("native-fields.acaprj"),
        "[project]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = [\"acacia-script-rs\"]\n[build]\nstartup_world = \"scene.acacia\"\n").unwrap();
    let mut write = acacia_asset::ProjectImportStore::begin_write(project.path()).unwrap();
    let _ = write.manifest_mut(&acacia_asset::ImportTarget::editor());
    write.commit().unwrap();
    let scene = format!(
        r#"
[node_file]
id = "10000000-0000-4000-8000-000000000001"
name = "Native fields"
format_version = {NODE_FORMAT}

[[node]]
id = "20000000-0000-4000-8000-000000000001"
name = "Viewport"
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.scripts."{}::Viewport"]
width = 3.2
"#,
        module_path!()
    );
    let path = project.path().join("scene.acacia");
    std::fs::write(&path, scene).unwrap();
    let world: NodeFile = toml::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut backend = RuntimePlayBackend::new(&[]);
    backend
        .set_controlled_clock(ControlledClock {
            frame_delta: 1.0 / 60.0,
            fixed_delta: None,
        })
        .unwrap();
    backend.enter(PlaySessionStart::new(&world, project.path())).unwrap();
    backend.step(1).unwrap();
    assert_eq!(position(&backend), [3.2, 1.0, 0.0]);
    (project, world, backend)
}

fn position(backend: &RuntimePlayBackend) -> [f32; 3] {
    backend.snapshot().unwrap().nodes[0]
        .transform_3d
        .as_ref()
        .unwrap()
        .position
}

#[test]
fn native_script_field_edits_preserve_runtime_state_without_managed_metadata() {
    let (_project, mut world, mut backend) = fixture();
    world.nodes[0]
        .scripts
        .values_mut()
        .next()
        .unwrap()
        .as_table_mut()
        .unwrap()
        .insert("width".into(), acacia_binary::Value::Float(6.4));
    let edit = backend.apply_node(&world.nodes[0], &LiveNodeEdit::Scripts);
    if edit.is_ok() {
        backend.step(1).unwrap();
    }
    let actual = position(&backend);
    backend.exit().unwrap();
    assert!(edit.is_ok(), "native live edit: {edit:?}");
    assert_eq!(actual, [6.4, 2.0, 0.0]);
}

#[test]
fn invalid_native_script_fields_leave_the_running_instance_unchanged() {
    let (_project, mut world, mut backend) = fixture();
    world.nodes[0]
        .scripts
        .values_mut()
        .next()
        .unwrap()
        .as_table_mut()
        .unwrap()
        .insert("width".into(), acacia_binary::Value::String("invalid".into()));
    let edit = backend.apply_node(&world.nodes[0], &LiveNodeEdit::Scripts);
    backend.step(1).unwrap();
    let actual = position(&backend);
    backend.exit().unwrap();
    let error = edit.unwrap_err();
    assert!(error.to_string().contains("FieldTypeMismatch"), "{error}");
    assert_eq!(actual, [3.2, 2.0, 0.0]);
}

#[test]
fn removing_a_running_native_script_during_play_is_rejected() {
    let (_project, mut world, mut backend) = fixture();
    world.nodes[0].scripts.clear();
    let error = backend.apply_node(&world.nodes[0], &LiveNodeEdit::Scripts).unwrap_err();
    backend.exit().unwrap();
    assert!(
        error
            .to_string()
            .contains("cannot be attached or removed by a live field update"),
        "{error}"
    );
}

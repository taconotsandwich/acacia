use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;

use super::*;
use acacia_editor::state::EditorState;
use acacia_light3d::{LightingBakeProfile, ProbeVolumeData};

mod drag;
mod input;
mod schema;
mod workflow;

fn saved() -> (tempfile::TempDir, EditorSession) {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    std::fs::create_dir(project.path().join("assets")).unwrap();
    let source = &*format!(
        r#"[node_file]
id = "00000000-0000-0000-0000-000000000071"
name = "Scene"
format_version = {NODE_FORMAT}
[[node]]
id = "00000000-0000-0000-0000-000000000072"
name = "Probes"
dimension = "3d"
[node.components.ProbeVolume]
mode = "Baked"
size = [1.0, 1.0, 1.0]
spacing = 1.0
blend_distance = 0.5
priority = 2
[[node]]
id = "00000000-0000-0000-0000-000000000073"
name = "Sun"
dimension = "3d"
[node.components.DirectionalLight3D]
intensity = 1000.0
color = [1.0, 1.0, 1.0]
atmosphere_light = "None"
casts_shadows = true
contact_shadows = false
angular_diameter = 0.00925
shadow_resolution = 1024
"#
    );
    std::fs::write(project.path().join("assets/scene.acacia"), source).unwrap();
    let mut state = EditorState::default();
    state.set_project("Lighting", project.path().to_string_lossy(), "Ready");
    state
        .load_world_document("assets/scene.acacia", acacia_node::parse_node_file(source).unwrap())
        .unwrap();
    (project, EditorSession::from_state(state))
}

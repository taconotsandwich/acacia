pub(super) const CAMERA_ID: &str = "81000000-0000-4000-8000-000000000011";
pub(super) const DISABLED_ROOT_ID: &str = "81000000-0000-4000-8000-000000000012";
pub(super) const FIXTURE_NAME: &str = "editor_authoring";
pub(super) const PROJECT_NAME: &str = "editor-authoring";
pub(super) const WORLD_ID: &str = "81000000-0000-4000-8000-000000000001";
pub(super) const WORLD_PATH: &str = "assets/worlds/main.acacia";
pub(super) const WORLD_ROOT_ID: &str = "81000000-0000-4000-8000-000000000010";

pub(super) const EXPECTED_SAVED_WORLD: &str = r#"[node_file]
id = "81000000-0000-4000-8000-000000000001"
name = "main"
format_version = 1

[node_file.settings]
ambient_color = [
    0.0,
    0.0,
    0.0,
]

[[node]]
id = "81000000-0000-4000-8000-000000000010"
name = "World"
order = 0
dimension = "3d"

[node.transform_3d]
position = [
    0.0,
    0.0,
    0.0,
]
rotation = [
    0.0,
    0.0,
    0.0,
    1.0,
]
scale = [
    1.0,
    1.0,
    1.0,
]

[[node]]
id = "81000000-0000-4000-8000-000000000012"
name = "Disabled Root"
order = 1
dimension = "general"

[node.components."acacia.core.Disabled"]

[[node]]
id = "81000000-0000-4000-8000-000000000011"
name = "Main Camera"
order = 0
parent = "81000000-0000-4000-8000-000000000010"
dimension = "3d"

[node.transform_3d]
position = [
    0.0,
    2.0,
    -6.0,
]
rotation = [
    0.0,
    0.0,
    0.0,
    1.0,
]
scale = [
    1.0,
    1.0,
    1.0,
]
"#;

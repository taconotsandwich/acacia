use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;

use std::path::{Path, PathBuf};

use acacia_binary::{Table, Value};
use acacia_core::{Asset, AssetId};
use acacia_node::NodeFile;

use super::super::player_parity::{ImportedAsset, source_path, stage_project_with};

pub(super) const CAMERA: &str = "00000000-0000-4000-8000-000000000001";
const MESH: &str = "00000000-0000-4000-8000-000000000002";
const MATERIAL: &str = "00000000-0000-4000-8000-000000000003";
const RENDERER: &str = "00000000-0000-4000-8000-000000000004";
const DOF: &str = "00000000-0000-4000-8000-000000000005";
const BLUR: &str = "00000000-0000-4000-8000-000000000006";
const AA: &str = "00000000-0000-4000-8000-000000000007";
const BLOOM: &str = "00000000-0000-4000-8000-000000000008";

pub(super) fn stage(root: &Path) -> (PathBuf, Vec<ImportedAsset>) {
    let mut material = Table::new();
    material.insert(
        "base_color".into(),
        Value::Array([0.0, 0.0, 4.0, 1.0].map(Value::Float).to_vec()),
    );
    let mut assets = vec![
        ImportedAsset {
            id: MESH.parse().unwrap(),
            type_name: acacia_mesh::Mesh::TYPE_NAME,
            bytes: acacia_mesh::encode_mesh(&acacia_mesh::primitives::cube_mesh()).unwrap(),
        },
        ImportedAsset {
            id: MATERIAL.parse().unwrap(),
            type_name: acacia_material::UnlitMaterial::TYPE_NAME,
            bytes: acacia_binary::binary_value::encode(&Value::Table(material)).unwrap(),
        },
    ];
    let sources = [
        (
            RENDERER,
            "acacia.render.renderer3d",
            format!(
                "type = \"acacia.render.renderer3d\"\nfeature_assets = [\"{DOF}\", \"{BLUR}\", \"{BLOOM}\", \"{AA}\"]\n"
            ),
        ),
        (
            DOF,
            "acacia.render3d.depthoffieldfeature",
            "type = \"acacia.render3d.depthoffieldfeature\"\nmax_blur_radius = 0.1\n".into(),
        ),
        (
            BLUR,
            "acacia.render3d.motionblurfeature",
            "type = \"acacia.render3d.motionblurfeature\"\namount = 1.0\nmax_blur_radius = 0.1\nsample_count = 16\n"
                .into(),
        ),
        (
            BLOOM,
            "acacia.post.bloomfeature",
            "type = \"acacia.post.bloomfeature\"\nenabled = false\n".into(),
        ),
        (
            AA,
            "acacia.post.antialiasingfeature",
            "type = \"acacia.post.antialiasingfeature\"\nmode = 0\n".into(),
        ),
    ];
    for (id, type_name, source) in &sources {
        let table: Table = toml::from_str(source).expect("authored renderer asset");
        assets.push(ImportedAsset {
            id: id.parse::<AssetId>().unwrap(),
            type_name,
            bytes: acacia_binary::binary_value::encode(&Value::Table(table)).unwrap(),
        });
    }
    let (project, assets) = stage_project_with(
        root,
        &["acacia-rendering", "acacia-rendering3d", "acacia-post", "acacia-window"],
        assets,
    );
    std::fs::create_dir_all(project.join("assets")).expect("asset sources");
    for (id, _, source) in sources {
        let asset = assets.iter().find(|asset| asset.id == id.parse().unwrap()).unwrap();
        std::fs::write(project.join(source_path(asset)), source).expect("write renderer source");
    }
    (project, assets)
}

pub(super) fn world(dof: bool, blur: bool, focus: f32, camera_x: f32) -> NodeFile {
    toml::from_str(&format!(
        r#"[node_file]
id = "00000000-0000-4000-8000-000000000010"
name = "CameraEffectsParity"
format_version = {NODE_FORMAT}

[[node]]
id = "{CAMERA}"
name = "Camera"
order = 0
dimension = "3d"

[node.transform_3d]
position = [{camera_x}, 0.0, 2.0]
rotation = [0.0, 1.0, 0.0, 0.0]

[node.components.Camera3D]
Renderer = "{RENDERER}"
ClearMode = "SolidColor"
ClearColorR = 4.0
ClearColorG = 0.0
ClearColorB = 0.0
ClearColorA = 1.0
ExposureMode = "Fixed"
ExposureEv100 = 0.0
LensAperture = 1.0
LensFocusDistance = {focus}

[node.components.CameraRenderOverrides]
FeatureEnabled = [
  {{ FeatureId = "acacia::depth_of_field", Enabled = {dof} }},
  {{ FeatureId = "acacia::motion_blur", Enabled = {blur} }},
]

[[node]]
id = "00000000-0000-4000-8000-000000000011"
name = "Blue plane"
order = 1
dimension = "3d"

[node.transform_3d]
position = [-2.0, 0.0, 0.0]
scale = [4.0, 4.0, 0.01]

[node.components.MeshFilter]
Mesh = "{MESH}"

[node.components.MeshRenderer]
Material = "{MATERIAL}"
"#
    ))
    .expect("camera effects world")
}

pub(super) fn shows(frame: &[u8]) -> bool {
    let pixels = frame.as_chunks::<4>().0;
    pixels.iter().any(|[r, g, b, _]| *r > 100 && *g < 50 && *b < 50)
        && pixels.iter().any(|[r, g, b, _]| *b > 100 && *g < 50 && *r < 50)
}

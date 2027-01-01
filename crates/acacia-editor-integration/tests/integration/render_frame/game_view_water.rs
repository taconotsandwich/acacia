//! Play in the editor shows the water the scene authors: the Game View's
//! capture of a world with an ocean under its camera is the frame the built
//! player renders of it, byte for byte, and that frame shows the ocean.

use acacia_gpu::GpuDevice;
use acacia_gpu_test_support::gpu_or_skip;
use acacia_node::NodeFile;

use super::game_view::Parity;
use super::one_render_at_a_time;
use super::player_parity::{ImportedAsset, WIDTH, assert_same_frame, source_path, stage_project_with};

/// The packages a 3D world with water renders with, in a window as the Game
/// View is.
const PACKAGES: &[&str] = &[
    "acacia-rendering",
    "acacia-rendering3d",
    "acacia-water",
    "acacia-window",
];

/// A camera ten metres up looking twenty degrees down along +Z, exposed for
/// the water, over a calm ocean under a sun behind it, as the water's own
/// render test stages it. With no wind the sea is still, so successive
/// frames match with the fixture's explicit non-temporal renderer.
fn water_scene() -> String {
    format!(
        r#"[node_file]
id = "00000000-0000-0000-0000-0000000000da"
name = "WaterParity"
format_version = {node_format}

[[node]]
id = "00000000-0000-0000-0000-0000000000d1"
name = "Camera"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 10.0, 0.0]
rotation = [0.1736482, 0.0, 0.0, 0.9848078]
scale = [1.0, 1.0, 1.0]

[node.components.Camera3D]
ClearMode = "SolidColor"
ClearColorR = 1.0
ClearColorG = 0.0
ClearColorB = 0.0
ClearColorA = 1.0
ExposureEv100 = 10.0

[[node]]
id = "00000000-0000-0000-0000-0000000000d2"
name = "Sun"
order = 1
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.4472136, 0.0, 0.0, 0.8944272]
scale = [1.0, 1.0, 1.0]

[node.components.DirectionalLight3D]
atmosphere_light = "None"
color = [1.0, 1.0, 1.0]
intensity = 100000.0
casts_shadows = true
contact_shadows = false
angular_diameter = 0.00925
shadow_resolution = 1024

[[node]]
id = "00000000-0000-0000-0000-0000000000d3"
name = "Ocean"
order = 2
dimension = "3d"

[node.components.WaterSurface]
kind = "ocean"
wind_speed = 0.0
"#,
        node_format = acacia_node::NODE_FILE_FORMAT
    )
}

#[test]
fn the_game_view_in_play_shows_the_water_the_built_player_draws() {
    let _guard = one_render_at_a_time();
    let temp = tempfile::tempdir().expect("tempdir");
    let world: NodeFile = toml::from_str(&water_scene()).expect("parse world");
    let sources = [
        (
            "00000000-0000-0000-0000-0000000000db",
            "acacia.render.renderer3d",
            "type = \"acacia.render.renderer3d\"\nfeature_assets = [\"00000000-0000-0000-0000-0000000000dc\"]\n",
        ),
        (
            "00000000-0000-0000-0000-0000000000dc",
            "acacia.post.antialiasingfeature",
            "type = \"acacia.post.antialiasingfeature\"\nmode = 0\n",
        ),
    ];
    let assets = sources
        .iter()
        .map(|(id, type_name, source)| {
            let table: acacia_binary::Table = toml::from_str(source).expect("authored water renderer");
            ImportedAsset {
                id: id.parse().expect("water renderer asset id"),
                type_name,
                bytes: acacia_binary::binary_value::encode(&acacia_binary::Value::Table(table)).unwrap(),
            }
        })
        .collect();
    let (project, assets) = stage_project_with(temp.path(), PACKAGES, assets);
    std::fs::create_dir_all(project.join("assets")).expect("water renderer sources");
    for (id, _, source) in sources {
        let asset = assets.iter().find(|asset| asset.id == id.parse().unwrap()).unwrap();
        std::fs::write(project.join(source_path(asset)), source).expect("write water renderer source");
    }
    let settings = project.join("settings/project");
    std::fs::create_dir_all(&settings).expect("water renderer settings");
    std::fs::write(
        settings.join("render_pipeline.acaciadata"),
        "type = \"acacia.render.renderpipeline\"\n\
         default_camera3d_renderer = \"00000000-0000-0000-0000-0000000000db\"\n",
    )
    .expect("write default water renderer");
    let staged = (project, assets);
    let config = super::graphics_config();
    let Some(gpu) = gpu_or_skip(GpuDevice::new_with_config(&config)) else {
        return;
    };
    let Some(parity) = Parity::stage(temp.path(), gpu, world, staged, shows_the_water) else {
        return;
    };

    let shown = parity.play_in_editor(|_, _, shown| shown);

    assert_same_frame("the Game View's capture of the water", &shown, &parity.rendered);
}

/// Whether the top row is the camera's clear colour, above the horizon, and
/// the bottom third of the frame is lit water, which is mostly blue.
fn shows_the_water(frame: &[u8]) -> bool {
    let pixels = frame.as_chunks::<4>().0;
    let clear = pixels[0];
    let top = &pixels[..WIDTH as usize];
    let bottom = &pixels[pixels.len() * 2 / 3..];
    top.iter().all(|pixel| *pixel == clear) && bottom.iter().all(lit_water)
}

/// Whether blue leads the pixel by a clear margin, as it does on lit water.
fn lit_water(&[red, green, blue, _]: &[u8; 4]) -> bool {
    blue >= 64 && u16::from(blue) >= u16::from(red.max(green)) + 32
}

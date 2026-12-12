//! Play in the editor shows the sky the scene authors: the Game View's
//! capture of a world whose camera clears to the sky is the frame the built
//! player renders of it, byte for byte, and that frame is the sky.

use acacia_node::NODE_FILE_FORMAT as NODE_FORMAT;

use acacia_core::AssetId;
use acacia_gpu::GpuDevice;
use acacia_gpu_test_support::gpu_or_skip;
use acacia_node::NodeFile;
use acacia_render3d::ExposureSettings;

use super::game_view::Parity;
use super::one_render_at_a_time;
use super::player_parity::{ImportedAsset, assert_same_frame, stage_project_with};

const FACE_ID: &str = "66666666-6666-4666-8666-666666666666";

/// The packages a 3D world with a sky renders with, in a window as the Game
/// View is.
const PACKAGES: &[&str] = &[
    "acacia-rendering",
    "acacia-rendering3d",
    "acacia-environment3d",
    "acacia-window",
];

#[test]
fn the_game_view_in_play_shows_the_sky_the_built_player_draws() {
    let _guard = one_render_at_a_time();
    let temp = tempfile::tempdir().expect("tempdir");
    let staged = stage_project_with(temp.path(), PACKAGES, vec![green_face()]);
    let config = super::graphics_config();
    let Some(gpu) = gpu_or_skip(GpuDevice::new_with_config(&config)) else {
        return;
    };
    let Some(parity) = Parity::stage(temp.path(), gpu, sky_world(), staged, shows_the_sky) else {
        return;
    };

    let shown = parity.play_in_editor(|_, _, shown| shown);

    assert_same_frame("the Game View's capture of the sky", &shown, &parity.rendered);
}

/// A camera that clears to the sky, and a cubemap sky whose six faces are
/// the one green face.
fn sky_world() -> NodeFile {
    // A texel of one leaves the camera's default exposure at one.
    let exposure = ExposureSettings::default();
    let luminance = 1.0 / exposure.exposure_multiplier_at(exposure.ev100);
    let faces = [
        "positive_x",
        "negative_x",
        "positive_y",
        "negative_y",
        "positive_z",
        "negative_z",
    ]
    .map(|face| format!("{face} = \"{FACE_ID}\"\n"))
    .concat();
    toml::from_str(&format!(
        r#"[node_file]
id = "00000000-0000-0000-0000-0000000000ca"
name = "SkyParity"
format_version = {NODE_FORMAT}

[[node]]
id = "00000000-0000-0000-0000-0000000000c1"
name = "Camera"
order = 0
dimension = "3d"

[node.components.Camera3D]
ClearMode = "Sky"

[[node]]
id = "00000000-0000-0000-0000-0000000000c2"
name = "Sky"
order = 1
dimension = "3d"

[node.components.SkyCubemap]
{faces}luminance = {luminance:?}
rotation = 0.0
"#
    ))
    .expect("parse world")
}

/// A one-texel green texture, as its import writes it: ATEX v1, then
/// version, width, height, the RGBA8 format's stable id (0), the mip count,
/// and the one mip's byte length before its texel.
fn green_face() -> ImportedAsset {
    let mut bytes = b"ATEX".to_vec();
    for value in [acacia_image::ATEX_VERSION, 1, 1, 0, 1, 4] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes.extend_from_slice(&[0, 255, 0, 255]);
    ImportedAsset {
        id: FACE_ID.parse::<AssetId>().expect("valid asset id"),
        type_name: "acacia.image.texture",
        bytes,
    }
}

/// Whether the sky fills most of the frame.
fn shows_the_sky(frame: &[u8]) -> bool {
    let pixels = frame.as_chunks::<4>().0;
    let green = pixels
        .iter()
        .filter(|[red, green, blue, _]| {
            *green > 96 && *green > red.saturating_add(48) && *green > blue.saturating_add(48)
        })
        .count();
    green > pixels.len() / 2
}

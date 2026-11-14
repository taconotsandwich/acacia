use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_terrain::terrain2d::{ShapeProfile, StoredShapeFill, StoredShapeProfile};

use super::import_catalog::publish;
use super::*;

fn publish_green_profile(project: &std::path::Path) -> AssetId {
    let texture = AssetId::new();
    let mut image = b"ATEX".to_vec();
    for value in [
        1u32,
        1,
        1,
        acacia_image::ImageFormat::Rgba8.stable_id(),
        1,
        4,
    ] {
        image.extend_from_slice(&value.to_le_bytes());
    }
    image.extend_from_slice(&[0, 255, 0, 255]);
    publish::<acacia_image::Texture>(project, texture, &image);
    let profile = AssetId::new();
    let stored = StoredShapeProfile {
        fill: StoredShapeFill {
            texture: Some(texture),
            ..Default::default()
        },
        ..Default::default()
    };
    publish::<ShapeProfile>(
        project,
        profile,
        &acacia_binary::binary_value::encode(&acacia_binary::to_value(stored).unwrap()).unwrap(),
    );
    profile
}

fn terrain_world(profile: AssetId) -> NodeFile {
    let mut terrain = node_2d(Uuid::new_v4(), [0.0, 0.0]);
    terrain.components.insert(
        "Terrain2D".into(),
        toml::from_str(&format!(
            "Profile = \"{profile}\"\n\
             [[Points]]\nPositionX = -0.16\nPositionY = -0.16\n\
             [[Points]]\nPositionX = 0.16\nPositionY = -0.16\n\
             [[Points]]\nPositionX = 0.16\nPositionY = 0.16\n\
             [[Points]]\nPositionX = -0.16\nPositionY = 0.16\n"
        ))
        .unwrap(),
    );
    test_world(vec![terrain])
}

#[test]
fn viewport_world_draws_a_terrain2d() {
    let project = tempfile::tempdir().unwrap();
    let profile = publish_green_profile(project.path());
    let gpu = crate::viewport_world::shared_test_gpu().expect("GPU owner requires an adapter");
    let mut renderer = ViewportRenderer::new_with_gpu(64, 64, gpu);
    crate::viewport_startup::configure_viewport_project_assets(&mut renderer, project.path())
        .unwrap();
    renderer.set_world(&terrain_world(profile)).unwrap();
    renderer.set_view_mode(ViewportViewMode::D2);
    assert!(renderer.has_2d_editor_surface());

    let pixels = renderer
        .capture_frame(
            ViewportSurfaceKind::EditorWorld,
            crate::render_coordinator::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap();
    let pixel = pixels.as_chunks::<4>().0[24 * 64 + 40];
    assert!(
        pixel[1] > 200 && pixel[0] < 60 && pixel[2] < 60,
        "the imported Terrain2D fill should be green: {pixel:?}"
    );
    assert_eq!(renderer.viewport_asset_status().shape_profiles, 1);
    assert_eq!(renderer.viewport_asset_status().missing, 0);
}

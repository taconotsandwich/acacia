use acacia_terrain::terrain2d::{ShapeProfile, StoredShapeFill, StoredShapeProfile};

use super::import_catalog::publish;
use super::*;

pub fn publish_green_profile(project: &std::path::Path) -> AssetId {
    let texture = AssetId::new();
    let mut image = b"ATEX".to_vec();
    for value in [
        acacia_image::ATEX_VERSION,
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

pub fn terrain_world(profile: AssetId) -> NodeFile {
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

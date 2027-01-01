use acacia_core::engine::ToGlam;
use acacia_ecs::{World, WorldTransform3D};
use acacia_editor::package::{PreviewMarker, PreviewMarkers};
use acacia_material::{MaterialStore, UnlitMaterial};
use acacia_render3d::components::{MeshFilter, MeshRenderer};
use glam::Vec4;

use super::{COLORS, spawn};

#[test]
fn each_marker_glows_with_the_light_of_its_palette_entry() {
    let mut world = World::new();
    world.register_component::<MeshRenderer>("MeshRenderer");
    world.register_component::<MeshFilter>("MeshFilter");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.insert_resource(MaterialStore::new());
    let markers = PreviewMarkers {
        markers: (0..COLORS.len())
            .map(|color| PreviewMarker {
                position: [0.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
                scale: [1.0; 3],
                color,
            })
            .collect(),
        ..PreviewMarkers::default()
    };

    let spawned = spawn(&mut world, &markers);

    let store = world.resource::<MaterialStore>();
    assert_eq!(spawned.len(), COLORS.len());
    for (entity, light) in spawned.into_iter().zip(COLORS) {
        let material = world.get_component::<MeshRenderer>(entity).unwrap().material();
        let drawn = store
            .get::<UnlitMaterial>(material.into())
            .unwrap()
            .base_color()
            .to_linear();
        assert!(
            drawn.to_glam().abs_diff_eq(Vec4::from_array(light), 1e-6),
            "{drawn} is not {light:?}"
        );
    }
}

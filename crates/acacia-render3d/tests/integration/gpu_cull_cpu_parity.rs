use acacia_core::Frustum;
use acacia_core::engine::ToScript;
use acacia_ecs::WorldTransform3D;
use acacia_render3d::InstanceData;
use acacia_render3d::{Camera3D, CameraLens, ProjectionType};
use glam::{Quat, Vec3};

fn cpu_frustum_cull_count(instances: &[InstanceData], frustum: &Frustum) -> u32 {
    instances
        .iter()
        .filter(|instance| {
            frustum.contains_sphere(Vec3::from(instance.bounds_center).to_script(), instance.bounds_radius)
        })
        .count() as u32
}

fn make_instance(position: Vec3, radius: f32) -> InstanceData {
    InstanceData {
        model_matrix: [[0.0; 4]; 4],
        previous_model_matrix: [[0.0; 4]; 4],
        bounds_center: position.into(),
        bounds_radius: radius,
        mesh_id: 0,
        material_id: 0,
        entity_index: 0,
        lod_level: 0,
        crossfade_factor: 0.0,
        gi_index: 0,
        layer_mask: 0,
        flags: 0,
    }
}

fn default_camera_setup() -> (Camera3D, WorldTransform3D) {
    let camera = Camera3D::default()
        .with_projection_type(ProjectionType::Perspective)
        .with_aspect(16.0 / 9.0)
        .unwrap()
        .with_lens(
            CameraLens::default()
                .with_field_of_view(std::f32::consts::FRAC_PI_2)
                .with_near_clip(0.1)
                .with_far_clip(100.0),
        )
        .unwrap();
    let transform =
        acacia_ecs::engine::world_transform_3d(Vec3::ZERO, Quat::from_rotation_y(std::f32::consts::PI), Vec3::ONE);
    (camera, transform)
}

#[test]
fn cpu_reference_counts_known_fixture() {
    let (camera, transform) = default_camera_setup();
    let frustum = camera.frustum(&transform);
    let mut instances = Vec::new();
    for index in 0..5 {
        instances.push(make_instance(Vec3::new(0.0, 0.0, -2.0 - index as f32), 0.5));
        instances.push(make_instance(Vec3::new(0.0, 0.0, 5.0 + index as f32), 0.5));
        instances.push(make_instance(Vec3::new(500.0 + index as f32, 0.0, -10.0), 0.5));
    }
    assert_eq!(cpu_frustum_cull_count(&instances, &frustum), 5);
}

#[test]
fn cpu_reference_handles_empty_input() {
    let (camera, transform) = default_camera_setup();
    assert_eq!(cpu_frustum_cull_count(&[], &camera.frustum(&transform)), 0);
}

#[test]
fn dense_fixture_stays_inside_frustum() {
    let (camera, transform) = default_camera_setup();
    let frustum = camera.frustum(&transform);
    let mut instances = Vec::new();
    for x in 0..4 {
        for y in 0..4 {
            for z in 0..4 {
                instances.push(make_instance(
                    Vec3::new(x as f32 * 0.5 - 1.0, y as f32 * 0.5 - 1.0, -2.0 - z as f32 * 1.5),
                    0.1,
                ));
            }
        }
    }
    assert_eq!(cpu_frustum_cull_count(&instances, &frustum), 64);
}

#[test]
fn batch_count_matches_per_instance_reference() {
    let (camera, transform) = default_camera_setup();
    let frustum = camera.frustum(&transform);
    let instances = [
        make_instance(Vec3::new(0.0, 0.0, -5.0), 1.0),
        make_instance(Vec3::new(0.0, 0.0, 50.0), 1.0),
        make_instance(Vec3::new(-1000.0, 0.0, -5.0), 1.0),
        make_instance(Vec3::new(0.0, 0.0, -200.0), 1.0),
        make_instance(Vec3::new(0.5, 0.5, -3.0), 0.5),
    ];
    let manual = instances
        .iter()
        .filter(|instance| {
            frustum.contains_sphere(Vec3::from(instance.bounds_center).to_script(), instance.bounds_radius)
        })
        .count() as u32;
    assert_eq!(cpu_frustum_cull_count(&instances, &frustum), manual);
}

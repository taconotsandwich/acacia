use acacia_core::engine::ToScript;
use acacia_core::{ComponentTypeId, Rect, Vector2};
use acacia_ecs::{World, WorldTransform2D};
use acacia_gpu::{RuntimeRenderTextureRegistry, TextureFormat};
use acacia_render2d::{Camera2D, PixelsPerUnit, RenderCamera2D, ScreenSize, active_render_camera_2d};
use glam::Vec2;

use super::camera_viewport;

#[derive(acacia_ecs::Component)]
#[component(clone = never)]
struct DifferentCameraArchetype;

fn camera(priority: i32) -> Camera2D {
    Camera2D::default().with_priority(priority)
}

fn transform(position: Vec2) -> WorldTransform2D {
    acacia_ecs::engine::world_transform_2d(position, 0.0, glam::Vec2::ONE)
}

fn world() -> World {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<DifferentCameraArchetype>("DifferentCameraArchetype");
    world.insert_resource(ScreenSize::new(200, 100));
    world.insert_resource(PixelsPerUnit::new(10.0));
    world
}

fn camera_iteration_order(world: &World) -> Vec<acacia_core::Entity> {
    let camera = ComponentTypeId::of::<Camera2D>();
    let transform = ComponentTypeId::of::<WorldTransform2D>();
    world
        .archetypes()
        .tables()
        .filter(|table| table.has_component(camera) && table.has_component(transform))
        .flat_map(|table| table.rows().map(|(_, entity)| entity))
        .collect()
}

fn active_viewport(world: &World) -> Option<Rect> {
    active_render_camera_2d(world).map(|camera| camera_viewport(world, &camera))
}

#[test]
fn equal_priority_viewport_uses_lower_entity_index_across_archetypes() {
    let mut world = world();
    let lower = world.spawn();
    world.add_component(lower, camera(7));
    world.add_component(lower, transform(Vec2::new(2.0, 3.0)));
    world.add_component(lower, DifferentCameraArchetype);

    let higher = world.spawn();
    world.add_component(higher, camera(7));
    world.add_component(higher, transform(Vec2::new(50.0, 60.0)));

    assert_eq!(camera_iteration_order(&world), vec![higher, lower]);
    assert_eq!(
        active_viewport(&world).map(|viewport| viewport.center()),
        Some(Vec2::new(2.0, 3.0)).to_script()
    );
}

#[test]
fn viewport_ignores_disabled_high_priority_camera() {
    let mut world = world();
    let disabled = world.spawn();
    world.add_component(disabled, camera(100));
    world.set_component_enabled::<Camera2D>(disabled, false);
    world.add_component(disabled, transform(Vec2::new(50.0, 50.0)));

    let enabled = world.spawn();
    world.add_component(enabled, camera(1));
    world.add_component(enabled, transform(Vec2::new(2.0, 3.0)));

    assert_eq!(
        active_viewport(&world).map(|viewport| viewport.center()),
        Some(Vec2::new(2.0, 3.0)).to_script()
    );
}

#[test]
fn a_camera_with_a_target_texture_sees_the_targets_extent() {
    let mut world = world();
    let mut targets = RuntimeRenderTextureRegistry::new();
    let target = targets
        .create(40, 20, TextureFormat::Rgba8UnormSrgb)
        .expect("a render texture");
    world.insert_resource(targets);
    let camera = RenderCamera2D {
        entity: world.spawn(),
        camera: Camera2D::default()
            .with_target_texture(acacia_core::engine::texture_ref_from_parts(
                acacia_core::engine::TextureRefParts::RuntimeRenderTexture(target.value()),
            ))
            .unwrap(),
        transform: transform(Vec2::ZERO),
    };

    let viewport = camera_viewport(&world, &camera);

    assert_eq!(
        (viewport.min(), viewport.max()),
        (Vector2::new(-2.0, -1.0), Vector2::new(2.0, 1.0))
    );
}

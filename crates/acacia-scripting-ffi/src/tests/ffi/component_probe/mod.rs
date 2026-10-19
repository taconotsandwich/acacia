#[cfg(any(
    feature = "dimension-2d",
    feature = "dimension-3d",
    all(feature = "acacia-rendering2d", feature = "acacia-physics2d"),
    feature = "acacia-particles3d"
))]
use super::*;
#[cfg(all(feature = "dimension-3d", feature = "dimension-2d"))]
use acacia_ecs::LocalTransform2D;
#[cfg(feature = "dimension-3d")]
use acacia_ecs::LocalTransform3D;
#[cfg(any(
    feature = "dimension-2d",
    feature = "dimension-3d",
    all(feature = "acacia-rendering2d", feature = "acacia-physics2d"),
    feature = "acacia-particles3d"
))]
use acacia_ecs::World;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
const COMPONENT_CATEGORY: u32 = 0;
#[cfg(all(feature = "acacia-rendering2d", feature = "acacia-physics2d"))]
const COLLIDER_2D_CATEGORY: u32 = 1;
#[cfg(feature = "acacia-particles3d")]
const RENDERER_3D_CATEGORY: u32 = 7;
#[cfg(feature = "acacia-particles3d")]
const PARTICLE_EMITTER_KIND: u32 = 31;
#[cfg(feature = "acacia-particles3d")]
const GPU_PARTICLE_EMITTER_KIND: u32 = 66;
/// The C# `ParticleSystem3D` base: every 3D particle system.
#[cfg(feature = "acacia-particles3d")]
const PARTICLE_SYSTEM_3D_CATEGORY: u32 = 9;
#[cfg(feature = "dimension-3d")]
const TRANSFORM_3D_KIND: u32 = 33;
#[cfg(all(feature = "acacia-rendering2d", feature = "acacia-physics2d"))]
const CAMERA_2D_KIND: u32 = 34;
#[cfg(all(feature = "acacia-rendering2d", feature = "acacia-physics2d"))]
const RIGIDBODY_2D_KIND: u32 = 35;
#[cfg(all(feature = "acacia-rendering2d", feature = "acacia-physics2d"))]
const CIRCLE_COLLIDER_2D_KIND: u32 = 43;
#[cfg(all(feature = "dimension-3d", feature = "dimension-2d"))]
const TRANSFORM_2D_KIND: u32 = 53;
#[cfg(feature = "dimension-3d")]
const ZONE_3D_KIND: u32 = 68;
#[cfg(feature = "dimension-2d")]
const ZONE_2D_KIND: u32 = 69;
/// The retired `ParticleSystemRenderer3D` facade's kind.
#[cfg(feature = "acacia-particles3d")]
const RETIRED_PARTICLE_RENDERER_KIND: u32 = 60;

#[cfg(all(feature = "dimension-3d", feature = "dimension-2d"))]
#[test]
fn generated_probe_splits_transform_3d_and_transform_2d() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    world.register_component::<LocalTransform2D>("LocalTransform2D");

    let three_d = world.spawn();
    world.add_component(three_d, LocalTransform3D::identity());

    let two_d = world.spawn();
    world.add_component(two_d, LocalTransform2D::identity());

    let bare = world.spawn();

    assert_eq!(
        managed_component_exists(&world, three_d, TRANSFORM_3D_KIND),
        Some(true)
    );
    assert_eq!(
        managed_component_exists(&world, three_d, TRANSFORM_2D_KIND),
        Some(false)
    );
    assert_eq!(
        managed_component_exists(&world, two_d, TRANSFORM_2D_KIND),
        Some(true)
    );
    assert_eq!(
        managed_component_exists(&world, two_d, TRANSFORM_3D_KIND),
        Some(false)
    );
    assert_eq!(
        managed_component_exists(&world, bare, TRANSFORM_3D_KIND),
        Some(false)
    );
    assert_eq!(
        managed_component_exists(&world, bare, TRANSFORM_2D_KIND),
        Some(false)
    );
}

#[cfg(feature = "dimension-3d")]
#[test]
fn generated_component_category_counts_transform() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("LocalTransform3D");

    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());

    assert_eq!(
        managed_component_count(&world, entity, COMPONENT_CATEGORY),
        Some(1)
    );
    assert_eq!(
        managed_component_at(&world, entity, COMPONENT_CATEGORY, 0),
        Some(TRANSFORM_3D_KIND)
    );
}

#[cfg(feature = "dimension-2d")]
#[test]
fn a_2d_zone_is_a_managed_component() {
    let mut world = World::new();
    world.register_component::<acacia_zone::Zone2D>("Zone2D");

    let zone = world.spawn();
    world.add_component(zone, acacia_zone::Zone2D::default());
    let bare = world.spawn();

    assert_eq!(
        managed_component_exists(&world, zone, ZONE_2D_KIND),
        Some(true)
    );
    assert_eq!(
        managed_component_exists(&world, bare, ZONE_2D_KIND),
        Some(false)
    );
    assert_eq!(
        managed_component_first(&world, zone, COMPONENT_CATEGORY),
        Some(ZONE_2D_KIND)
    );
}

#[cfg(feature = "dimension-3d")]
#[test]
fn a_zone_is_a_managed_component() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    world.register_component::<acacia_zone::Zone3D>("Zone3D");

    let zone = world.spawn();
    world.add_component(zone, LocalTransform3D::identity());
    world.add_component(zone, acacia_zone::Zone3D::default());
    let bare = world.spawn();

    assert_eq!(
        managed_component_exists(&world, zone, ZONE_3D_KIND),
        Some(true)
    );
    assert_eq!(
        managed_component_exists(&world, bare, ZONE_3D_KIND),
        Some(false)
    );
    assert_eq!(
        managed_component_count(&world, zone, COMPONENT_CATEGORY),
        Some(2)
    );
    assert_eq!(
        managed_component_at(&world, zone, COMPONENT_CATEGORY, 1),
        Some(ZONE_3D_KIND)
    );
}

#[cfg(all(feature = "acacia-rendering2d", feature = "acacia-physics2d"))]
#[test]
fn generated_probe_exposes_2d_components_and_categories() {
    let mut world = World::new();
    world.register_component::<acacia_render2d::Camera2D>("Camera2D");
    world.register_component::<acacia_physics2d::Rigidbody2D>("Rigidbody2D");
    world.register_component::<acacia_physics2d::Collider2D>("Collider2D");

    let camera = world.spawn();
    world.add_component(camera, acacia_render2d::Camera2D::default());

    let body = world.spawn();
    world.add_component(body, acacia_physics2d::Rigidbody2D::default());

    let collider = world.spawn();
    world.add_component(collider, acacia_physics2d::Collider2D::circle(1.0));

    assert_eq!(
        managed_component_exists(&world, camera, CAMERA_2D_KIND),
        Some(true)
    );
    assert_eq!(
        managed_component_exists(&world, body, RIGIDBODY_2D_KIND),
        Some(true)
    );
    assert_eq!(
        managed_component_exists(&world, collider, CIRCLE_COLLIDER_2D_KIND),
        Some(true)
    );
    assert_eq!(
        managed_component_first(&world, collider, COLLIDER_2D_CATEGORY),
        Some(CIRCLE_COLLIDER_2D_KIND)
    );
}

#[cfg(feature = "acacia-particles3d")]
#[test]
fn a_particle_system_is_not_a_renderer() {
    let mut world = World::new();
    world.register_component::<acacia_vfx::CpuParticleSystem3D>("CpuParticleSystem3D");

    let entity = world.spawn();
    world.add_component(entity, acacia_vfx::CpuParticleSystem3D::default());

    assert_eq!(
        managed_component_exists(&world, entity, PARTICLE_EMITTER_KIND),
        Some(true)
    );
    assert_eq!(
        managed_component_exists(&world, entity, RETIRED_PARTICLE_RENDERER_KIND),
        None,
        "the renderer facade kind is retired"
    );
    assert_eq!(
        managed_component_count(&world, entity, RENDERER_3D_CATEGORY),
        Some(0)
    );
    assert_eq!(
        managed_component_first(&world, entity, RENDERER_3D_CATEGORY),
        None
    );
}

#[cfg(feature = "acacia-particles3d")]
#[test]
fn the_particle_system_base_finds_either_backend() {
    let mut world = World::new();
    world.register_component::<acacia_vfx::CpuParticleSystem3D>("CpuParticleSystem3D");
    world.register_component::<acacia_vfx::GpuParticleSystem3D>("GpuParticleSystem3D");

    let gpu = world.spawn();
    world.add_component(gpu, acacia_vfx::GpuParticleSystem3D::default());
    assert_eq!(
        managed_component_exists(&world, gpu, GPU_PARTICLE_EMITTER_KIND),
        Some(true)
    );
    assert_eq!(
        managed_component_first(&world, gpu, PARTICLE_SYSTEM_3D_CATEGORY),
        Some(GPU_PARTICLE_EMITTER_KIND)
    );

    // A hand-built node with both reports the CPU one first.
    world.add_component(gpu, acacia_vfx::CpuParticleSystem3D::default());
    assert_eq!(
        managed_component_count(&world, gpu, PARTICLE_SYSTEM_3D_CATEGORY),
        Some(2)
    );
    assert_eq!(
        managed_component_first(&world, gpu, PARTICLE_SYSTEM_3D_CATEGORY),
        Some(PARTICLE_EMITTER_KIND)
    );
}

#[cfg(feature = "dimension-3d")]
mod enable;

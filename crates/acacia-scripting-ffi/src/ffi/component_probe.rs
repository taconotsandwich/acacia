pub fn managed_component_category_exists(category: u32) -> bool {
    (0..=7).contains(&category)
}

pub fn managed_component_kind_in_category(kind: u32, category: u32) -> bool {
    match category {
        0 => kind <= 65,
        1 => (43..=47).contains(&kind),
        2 => (3..=9).contains(&kind),
        3 => (48..=52).contains(&kind),
        4 => (21..=26).contains(&kind),
        5 => matches!(kind, 16 | 17 | 18 | 29 | 30 | 32 | 60),
        6 => matches!(kind, 32),
        7 => matches!(kind, 16 | 17 | 18 | 29 | 30 | 60),
        _ => false,
    }
}

macro_rules! gated_component_exists {
    ($cfg:meta, $expr:expr) => {{
        #[cfg($cfg)]
        {
            Some($expr)
        }
        #[cfg(not($cfg))]
        {
            None
        }
    }};
}

#[path = "component_probe/animation.rs"]
mod animation;
#[path = "component_probe/audio.rs"]
mod audio;
#[path = "component_probe/core.rs"]
mod core;
#[path = "component_probe/exports.rs"]
mod exports;
#[path = "component_probe/navigation.rs"]
mod navigation;
#[path = "component_probe/packages.rs"]
mod packages;
#[path = "component_probe/particles.rs"]
mod particles;
#[path = "component_probe/physics2d.rs"]
mod physics2d;
#[path = "component_probe/physics3d.rs"]
mod physics3d;
#[path = "component_probe/render2d.rs"]
mod render2d;
#[path = "component_probe/render3d.rs"]
mod render3d;

pub use exports::{
    acacia_component_at, acacia_component_count, acacia_component_exists, acacia_component_first,
};

pub fn managed_component_exists(
    world: &acacia_ecs::world::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<bool> {
    core::exists(world, entity, kind)
        .or_else(|| animation::exists(world, entity, kind))
        .or_else(|| audio::exists(world, entity, kind))
        .or_else(|| packages::exists(world, entity, kind))
        .or_else(|| physics3d::exists(world, entity, kind))
        .or_else(|| render3d::exists(world, entity, kind))
        .or_else(|| particles::exists(world, entity, kind))
        .or_else(|| render2d::exists(world, entity, kind))
        .or_else(|| physics2d::exists(world, entity, kind))
        .or_else(|| navigation::exists(world, entity, kind))
}
pub fn managed_component_first(
    world: &acacia_ecs::world::World,
    entity: acacia_core::Entity,
    category: u32,
) -> Option<u32> {
    if !managed_component_category_exists(category) {
        return None;
    }
    (0..=65).find(|kind| {
        managed_component_kind_in_category(*kind, category)
            && managed_component_exists(world, entity, *kind) == Some(true)
    })
}

pub fn managed_component_count(
    world: &acacia_ecs::world::World,
    entity: acacia_core::Entity,
    category: u32,
) -> Option<u32> {
    if !managed_component_category_exists(category) {
        return None;
    }
    Some(
        (0..=65)
            .filter(|kind| {
                managed_component_kind_in_category(*kind, category)
                    && managed_component_exists(world, entity, *kind) == Some(true)
            })
            .count() as u32,
    )
}

pub fn managed_component_at(
    world: &acacia_ecs::world::World,
    entity: acacia_core::Entity,
    category: u32,
    index: u32,
) -> Option<u32> {
    if !managed_component_category_exists(category) {
        return None;
    }
    (0..=65)
        .filter(|kind| {
            managed_component_kind_in_category(*kind, category)
                && managed_component_exists(world, entity, *kind) == Some(true)
        })
        .nth(index as usize)
}

#[cfg(test)]
mod tests {
    #[cfg(any(
        feature = "internal-core3d",
        all(feature = "acacia-render2d", feature = "acacia-physics2d"),
        feature = "acacia-particles3d"
    ))]
    use super::*;
    #[cfg(feature = "internal-core3d")]
    use acacia_ecs::LocalTransform3D;
    #[cfg(all(feature = "internal-core3d", feature = "internal-core2d"))]
    use acacia_ecs::LocalTransform2D;
    #[cfg(any(
        feature = "internal-core3d",
        all(feature = "acacia-render2d", feature = "acacia-physics2d"),
        feature = "acacia-particles3d"
    ))]
    use acacia_ecs::World;

    #[cfg(feature = "internal-core3d")]
    const COMPONENT_CATEGORY: u32 = 0;
    #[cfg(all(feature = "acacia-render2d", feature = "acacia-physics2d"))]
    const COLLIDER_2D_CATEGORY: u32 = 1;
    #[cfg(feature = "acacia-particles3d")]
    const RENDERER_3D_CATEGORY: u32 = 7;
    #[cfg(feature = "acacia-particles3d")]
    const PARTICLE_EMITTER_KIND: u32 = 31;
    #[cfg(feature = "internal-core3d")]
    const TRANSFORM_3D_KIND: u32 = 33;
    #[cfg(all(feature = "acacia-render2d", feature = "acacia-physics2d"))]
    const CAMERA_2D_KIND: u32 = 34;
    #[cfg(all(feature = "acacia-render2d", feature = "acacia-physics2d"))]
    const RIGIDBODY_2D_KIND: u32 = 35;
    #[cfg(all(feature = "acacia-render2d", feature = "acacia-physics2d"))]
    const CIRCLE_COLLIDER_2D_KIND: u32 = 43;
    #[cfg(all(feature = "internal-core3d", feature = "internal-core2d"))]
    const TRANSFORM_2D_KIND: u32 = 53;
    #[cfg(feature = "acacia-particles3d")]
    const PARTICLE_SYSTEM_RENDERER_3D_KIND: u32 = 60;

    #[cfg(all(feature = "internal-core3d", feature = "internal-core2d"))]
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

    #[cfg(feature = "internal-core3d")]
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

    #[cfg(all(feature = "acacia-render2d", feature = "acacia-physics2d"))]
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
    fn generated_probe_exposes_particle_renderer_facade() {
        let mut world = World::new();
        world.register_component::<acacia_vfx::emitter::ParticleEmitter>("ParticleEmitter");

        let entity = world.spawn();
        world.add_component(entity, acacia_vfx::emitter::ParticleEmitter::default());

        assert_eq!(
            managed_component_exists(&world, entity, PARTICLE_EMITTER_KIND),
            Some(true)
        );
        assert_eq!(
            managed_component_exists(&world, entity, PARTICLE_SYSTEM_RENDERER_3D_KIND),
            Some(true)
        );
        assert_eq!(
            managed_component_count(&world, entity, RENDERER_3D_CATEGORY),
            Some(1)
        );
        assert_eq!(
            managed_component_first(&world, entity, RENDERER_3D_CATEGORY),
            Some(PARTICLE_SYSTEM_RENDERER_3D_KIND)
        );
    }
}

//! `ParallaxOffset` component + the system that computes it from
//! `ParallaxLayer` markers and the active 2D camera's world position.
//!
//! The parallax system is **non-mutating** against `GlobalTransform2D` — it
//! writes a sidecar `ParallaxOffset` component that the sprite render-feature
//! collect step adds to the sprite's world position when emitting an instance
//! and culling. Sort-derivation (YSort/IsometricSort) reads the *un-offset*
//! position so a parallax background's order doesn't drift with the camera.
//!
//! Children of parallax-tagged entities are not auto-offset; this is an
//! intentional simplification. Compose parallax layers as flat siblings under
//! the camera, not as a parent of decorations.

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::transform2d::GlobalTransform2D;
use acacia_ecs::world::World;
use acacia_ecs::Component;
use glam::Vec2;

use crate::camera2d::Camera2D;
use crate::sort::ParallaxLayer;

/// World-space offset applied to a parallax-tagged sprite at instance-emit
/// time. Written each tick by `parallax_offset_system`; consumed at collect.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize, Component,
)]
pub struct ParallaxOffset(pub Vec2);

/// Picks the active 2D camera's world position and writes `ParallaxOffset`
/// for every entity that has both `ParallaxLayer` and `GlobalTransform2D`.
///
/// Active-camera selection mirrors the 3D side: highest `Camera2D.priority`
/// wins; ties broken by entity-iteration order. With no Camera2D entity in
/// the world the system early-returns without touching components.
pub fn parallax_offset_system(world: &mut World) {
    let camera_tid = ComponentTypeId::of::<Camera2D>();
    let transform_tid = ComponentTypeId::of::<GlobalTransform2D>();
    let parallax_tid = ComponentTypeId::of::<ParallaxLayer>();

    let mut camera_position: Option<(Vec2, i32)> = None;
    for table in world.archetypes().tables_iter() {
        if !(table.has_component(camera_tid) && table.has_component(transform_tid)) {
            continue;
        }
        for &entity in table.entities() {
            let Some(cam) = world.get_component::<Camera2D>(entity).copied() else {
                continue;
            };
            if !cam.enabled {
                continue;
            }
            let Some(transform) = world.get_component::<GlobalTransform2D>(entity).copied() else {
                continue;
            };
            if camera_position
                .map(|(_, prio)| cam.priority > prio)
                .unwrap_or(true)
            {
                camera_position = Some((transform.position, cam.priority));
            }
        }
    }
    let Some((cam_pos, _)) = camera_position else {
        return;
    };

    let mut targets: Vec<(Entity, Vec2)> = Vec::new();
    for table in world.archetypes().tables_iter() {
        if !table.has_component(parallax_tid) {
            continue;
        }
        for &entity in table.entities() {
            let Some(layer) = world.get_component::<ParallaxLayer>(entity).copied() else {
                continue;
            };
            targets.push((entity, cam_pos * layer.scroll_factor));
        }
    }
    for (entity, offset) in targets {
        world.add_component(entity, ParallaxOffset(offset));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::transform2d::GlobalTransform2D;
    use acacia_ecs::world::World;

    fn make_global(pos: Vec2) -> GlobalTransform2D {
        GlobalTransform2D {
            position: pos,
            rotation: 0.0,
            scale: Vec2::ONE,
        }
    }

    #[test]
    fn parallax_writes_offset_from_camera_and_scroll_factor() {
        let mut world = World::new();
        world.register_component::<Camera2D>("Camera2D");
        world.register_component::<GlobalTransform2D>("GlobalTransform2D");
        world.register_component::<ParallaxLayer>("ParallaxLayer");
        world.register_component::<ParallaxOffset>("ParallaxOffset");

        let camera = world.spawn();
        world.add_component(camera, Camera2D::default());
        world.add_component(camera, make_global(Vec2::new(10.0, 20.0)));

        let bg = world.spawn();
        world.add_component(
            bg,
            ParallaxLayer {
                scroll_factor: Vec2::new(0.5, 0.5),
            },
        );
        world.add_component(bg, make_global(Vec2::ZERO));

        parallax_offset_system(&mut world);

        let offset = world.get_component::<ParallaxOffset>(bg).copied().unwrap();
        assert_eq!(offset.0, Vec2::new(5.0, 10.0));
    }

    #[test]
    fn parallax_no_op_without_camera() {
        let mut world = World::new();
        world.register_component::<Camera2D>("Camera2D");
        world.register_component::<GlobalTransform2D>("GlobalTransform2D");
        world.register_component::<ParallaxLayer>("ParallaxLayer");
        world.register_component::<ParallaxOffset>("ParallaxOffset");

        let bg = world.spawn();
        world.add_component(bg, ParallaxLayer::default());
        world.add_component(bg, make_global(Vec2::ZERO));

        parallax_offset_system(&mut world);

        assert!(world.get_component::<ParallaxOffset>(bg).is_none());
    }

    #[test]
    fn parallax_picks_highest_priority_camera() {
        let mut world = World::new();
        world.register_component::<Camera2D>("Camera2D");
        world.register_component::<GlobalTransform2D>("GlobalTransform2D");
        world.register_component::<ParallaxLayer>("ParallaxLayer");
        world.register_component::<ParallaxOffset>("ParallaxOffset");

        let low = world.spawn();
        world.add_component(
            low,
            Camera2D {
                priority: 0,
                ..Default::default()
            },
        );
        world.add_component(low, make_global(Vec2::new(1.0, 2.0)));

        let high = world.spawn();
        world.add_component(
            high,
            Camera2D {
                priority: 10,
                ..Default::default()
            },
        );
        world.add_component(high, make_global(Vec2::new(100.0, 200.0)));

        let bg = world.spawn();
        world.add_component(
            bg,
            ParallaxLayer {
                scroll_factor: Vec2::new(0.5, 0.5),
            },
        );
        world.add_component(bg, make_global(Vec2::ZERO));

        parallax_offset_system(&mut world);

        let offset = world.get_component::<ParallaxOffset>(bg).copied().unwrap();
        assert_eq!(offset.0, Vec2::new(50.0, 100.0));
    }
}

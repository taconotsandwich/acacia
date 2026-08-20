use acacia_ecs::World;
use acacia_render2d::{
    active_camera2d_with_transform, viewport_rect, PixelsPerUnit, Rect2, ScreenSize,
};

pub(crate) fn active_viewport(world: &World) -> Option<Rect2> {
    let screen = world
        .get_resource::<ScreenSize>()
        .map(|screen| *screen)
        .unwrap_or_default();
    let ppu = world
        .get_resource::<PixelsPerUnit>()
        .map(|ppu| *ppu)
        .unwrap_or_default();
    let (_, camera, transform) = active_camera2d_with_transform(world)?;
    Some(viewport_rect(&camera, transform.position, &screen, &ppu))
}

#[cfg(test)]
mod tests {
    use acacia_core::ComponentTypeId;
    use acacia_ecs::{GlobalTransform2D, World};
    use acacia_render2d::{Camera2D, PixelsPerUnit, ScreenSize};
    use glam::Vec2;

    use super::active_viewport;

    #[derive(acacia_ecs::Component)]
    struct DifferentCameraArchetype;

    fn camera(priority: i32, enabled: bool) -> Camera2D {
        Camera2D {
            priority,
            enabled,
            ..Camera2D::default()
        }
    }

    fn transform(position: Vec2) -> GlobalTransform2D {
        GlobalTransform2D {
            position,
            ..GlobalTransform2D::default()
        }
    }

    fn world() -> World {
        let mut world = World::new();
        world.register_component::<Camera2D>("Camera2D");
        world.register_component::<GlobalTransform2D>("GlobalTransform2D");
        world.register_component::<DifferentCameraArchetype>("DifferentCameraArchetype");
        world.insert_resource(ScreenSize {
            width: 200,
            height: 100,
        });
        world.insert_resource(PixelsPerUnit(10.0));
        world
    }

    fn camera_iteration_order(world: &World) -> Vec<acacia_core::Entity> {
        let camera = ComponentTypeId::of::<Camera2D>();
        let transform = ComponentTypeId::of::<GlobalTransform2D>();
        world
            .archetypes()
            .tables_iter()
            .filter(|table| table.has_component(camera) && table.has_component(transform))
            .flat_map(|table| table.entities().iter().copied())
            .collect()
    }

    #[test]
    fn equal_priority_viewport_uses_lower_entity_index_across_archetypes() {
        let mut world = world();
        let lower = world.spawn();
        world.add_component(lower, camera(7, true));
        world.add_component(lower, transform(Vec2::new(2.0, 3.0)));
        world.add_component(lower, DifferentCameraArchetype);

        let higher = world.spawn();
        world.add_component(higher, camera(7, true));
        world.add_component(higher, transform(Vec2::new(50.0, 60.0)));

        assert_eq!(camera_iteration_order(&world), vec![higher, lower]);
        assert_eq!(
            active_viewport(&world).map(|viewport| viewport.center()),
            Some(Vec2::new(2.0, 3.0))
        );
    }

    #[test]
    fn viewport_ignores_disabled_high_priority_camera() {
        let mut world = world();
        let disabled = world.spawn();
        world.add_component(disabled, camera(100, false));
        world.add_component(disabled, transform(Vec2::new(50.0, 50.0)));

        let enabled = world.spawn();
        world.add_component(enabled, camera(1, true));
        world.add_component(enabled, transform(Vec2::new(2.0, 3.0)));

        assert_eq!(
            active_viewport(&world).map(|viewport| viewport.center()),
            Some(Vec2::new(2.0, 3.0))
        );
    }
}

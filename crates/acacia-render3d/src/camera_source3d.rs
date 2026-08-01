use acacia_core::Entity;
use acacia_ecs::World;
use acacia_render::camera_source::{CameraRenderSource, CameraSourceKind};

use crate::camera3d::Camera3D;

/// Describe an authored 3D camera as the neutral compositor source contract.
///
/// `CameraRenderSource` is owned by the dimension-neutral render core, so the
/// 3D conversion is a free function here rather than an inherent constructor.
pub fn camera3d_render_source(entity: Entity, camera: &Camera3D) -> CameraRenderSource {
    CameraRenderSource {
        entity,
        kind: CameraSourceKind::Camera3D,
        priority: camera.priority,
        enabled: camera.enabled,
        render_type: camera.render_type,
        clear_mode: camera.clear_mode,
        viewport: camera.viewport.sanitized(),
        culling_mask: camera.culling_mask,
        target_texture: (camera.target_texture != 0).then_some(camera.target_texture),
    }
}

pub fn camera3d_sources_into(world: &World, sources: &mut Vec<CameraRenderSource>) {
    world.query_each::<(Entity, &Camera3D), ()>(|(entity, camera)| {
        if camera.enabled {
            sources.push(camera3d_render_source(entity, camera));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_render::camera_source::{collect_camera_sources, CameraSourceProviders};

    #[test]
    fn collect_camera_sources_sorts_by_target_priority_and_entity() {
        let mut world = World::new();
        world.register_component::<Camera3D>("Camera3D");
        world.insert_resource(CameraSourceProviders::new());
        world
            .resource_mut::<CameraSourceProviders>()
            .register(camera3d_sources_into);
        let low = world.spawn();
        let high = world.spawn();
        world.add_component(
            low,
            Camera3D {
                priority: -1,
                ..Camera3D::default()
            },
        );
        world.add_component(
            high,
            Camera3D {
                priority: 10,
                ..Camera3D::default()
            },
        );

        let sources = collect_camera_sources(&world);

        assert_eq!(
            sources
                .iter()
                .map(|source| source.entity)
                .collect::<Vec<_>>(),
            vec![low, high]
        );
        assert!(sources
            .iter()
            .all(|source| source.kind == CameraSourceKind::Camera3D));
    }

    #[test]
    fn collect_camera_sources_skips_disabled_camera3d() {
        let mut world = World::new();
        world.register_component::<Camera3D>("Camera3D");
        world.insert_resource(CameraSourceProviders::new());
        world
            .resource_mut::<CameraSourceProviders>()
            .register(camera3d_sources_into);
        let disabled = world.spawn();
        world.add_component(
            disabled,
            Camera3D {
                enabled: false,
                ..Camera3D::default()
            },
        );

        assert!(collect_camera_sources(&world).is_empty());
    }
}

use acacia_core::Entity;
use acacia_ecs::{Resource, World};

use crate::camera::{CameraClearMode, CameraRenderType, CameraViewport};
#[cfg(feature = "render3d")]
use crate::camera3d::Camera3D;

/// The authored camera component family that produced a render source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraSourceKind {
    Camera3D,
    Camera2D,
}

/// Camera-source description consumed by viewport/compositor planning.
///
/// The render backend still owns the concrete graph execution. This struct is
/// the neutral source contract: cameras provide view order, clear policy, layer
/// masks, target, and source domain without forcing 2D to masquerade as 3D.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraRenderSource {
    pub entity: Entity,
    pub kind: CameraSourceKind,
    pub priority: i32,
    pub enabled: bool,
    pub render_type: CameraRenderType,
    pub clear_mode: CameraClearMode,
    pub viewport: CameraViewport,
    pub culling_mask: u32,
    pub target_texture: Option<u64>,
}

impl CameraRenderSource {
    #[cfg(feature = "render3d")]
    pub fn from_camera3d(entity: Entity, camera: &Camera3D) -> Self {
        Self {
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
}

pub type CameraSourceProvider = fn(world: &World, sources: &mut Vec<CameraRenderSource>);

#[derive(Default)]
pub struct CameraSourceProviders {
    providers: Vec<CameraSourceProvider>,
}

impl Resource for CameraSourceProviders {}

impl CameraSourceProviders {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, provider: CameraSourceProvider) {
        self.providers.push(provider);
    }

    pub fn collect(&self, world: &World, sources: &mut Vec<CameraRenderSource>) {
        for provider in &self.providers {
            provider(world, sources);
        }
    }
}

/// Collect all active authored camera sources for compositor planning.
///
/// Base cameras sort by priority. Overlay cameras are collected too, but their
/// exact attachment to base cameras remains the job of `CameraOverlayStack`.
pub fn collect_camera_sources(world: &World) -> Vec<CameraRenderSource> {
    let mut sources = Vec::new();
    if let Some(providers) = world.get_resource::<CameraSourceProviders>() {
        providers.collect(world, &mut sources);
    }
    sources.sort_by_key(|source| {
        (
            source.target_texture.unwrap_or(0),
            source.priority,
            source.render_type as u8,
            source.entity.index(),
        )
    });
    sources
}

#[cfg(feature = "render3d")]
pub fn camera3d_sources_into(world: &World, sources: &mut Vec<CameraRenderSource>) {
    world.query_each::<(Entity, &Camera3D), ()>(|(entity, camera)| {
        if camera.enabled {
            sources.push(CameraRenderSource::from_camera3d(entity, camera));
        }
    });
}

#[cfg(all(test, feature = "render3d"))]
mod tests {
    use super::*;
    use acacia_ecs::World;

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

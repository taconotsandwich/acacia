//! Picking the World View's 3D tilemaps along a ray.

use acacia_ecs::GlobalTransform3D;
use acacia_editor_host::world_view::extensions::{
    WorldViewContext, WorldViewExtension, WorldViewExtensionProvider,
};
use glam::Vec3;

fn nearest_tilemap3d_hit(
    world: &acacia_ecs::World,
    origin: Vec3,
    dir: Vec3,
) -> Option<(f32, acacia_core::Entity)> {
    use acacia_tilemap::tilemap3d::Tilemap3D;

    let mut nearest: Option<(f32, acacia_core::Entity)> = None;
    world.for_each_instance::<Tilemap3D>(acacia_ecs::Active, |entity, tilemap| {
        let Some(transform) = world.get_component::<GlobalTransform3D>(entity) else {
            return;
        };
        if let Some(hit) = tilemap.raycast(origin, dir, f32::INFINITY, &transform)
            && nearest.is_none_or(|(best, _)| hit.distance < best)
        {
            nearest = Some((hit.distance, entity));
        }
    });
    nearest
}

struct TilemapPicking;

impl WorldViewExtension for TilemapPicking {
    fn pick_ray(
        &self,
        context: &WorldViewContext<'_>,
        origin: Vec3,
        direction: Vec3,
    ) -> Option<(f32, acacia_core::Entity)> {
        nearest_tilemap3d_hit(context.world, origin, direction)
    }
}

const TILEMAP3D_PICKING: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-tilemap3d",
    order: 80,
    create: || Box::new(TilemapPicking),
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(TILEMAP3D_PICKING);
}

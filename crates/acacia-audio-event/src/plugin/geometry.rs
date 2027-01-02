use acacia_audio_device::state::internal::AudioStateInternal as _;
use acacia_core::engine::ToScript;
use std::collections::HashMap;

use super::spatial::SurfaceMaterials;
use acacia_app::Time;
use acacia_audio_device::state::geometry::GeometryRay;
use acacia_audio_device::{Audio, AudioState};
use acacia_audio_spatial::spatial::paths::accumulate;
use acacia_audio_spatial::{
    geometry::AudioGeometryDimension, schema::AudioSurface, spatial::occlusion::AudioOcclusion,
};
use acacia_core::Entity;
use acacia_ecs::{Active, Query, Res, ResMut};
use acacia_loader::AssetServer;

#[allow(clippy::too_many_arguments)]
pub(super) fn update(
    audio: Option<ResMut<'_, Audio>>,
    time: Option<Res<'_, Time>>,
    listeners: Res<'_, super::listener_sync::ListenerSync>,
    surfaces: Query<'_, (Entity, &'static AudioSurface), Active>,
    mut materials: ResMut<'_, SurfaceMaterials>,
    assets: Option<Res<'_, AssetServer>>,
    #[cfg(feature = "physics-2d")] physics_2d: Option<Res<'_, acacia_physics2d::PhysicsWorlds2D>>,
    #[cfg(feature = "physics-3d")] physics_3d: Option<Res<'_, acacia_physics3d::PhysicsWorld3D>>,
) {
    let Some(mut audio) = audio else { return };
    let audio = AudioState::of_mut(&mut audio);
    let banks = audio.banks().clone();
    // Built on the first surface lookup: most updates run no surface ray.
    let mut by_entity: Option<HashMap<Entity, &str>> = None;
    let mut loss = |entity: Entity, blocked: AudioOcclusion| {
        let by_entity = by_entity.get_or_insert_with(|| {
            surfaces
                .iter()
                .map(|(entity, surface)| (entity, surface.material.as_str()))
                .collect()
        });
        by_entity
            .get(&entity)
            .and_then(|reference| materials.transmission(reference, &banks, assets.as_deref()))
            .unwrap_or(blocked)
    };
    audio.update_geometry_transmission(time.map_or(0.0, |value| value.delta_time()), |ray| {
        let owner = listeners.owner(ray.listener_index);
        let blocked = ray.options.blocked;
        match ray.options.dimension {
            AudioGeometryDimension::TwoD => {
                #[cfg(feature = "physics-2d")]
                {
                    physics_2d
                        .as_deref()
                        .and_then(|worlds| worlds.get(acacia_physics2d::WorldId2D::default()))
                        .map(|world| {
                            if ray.options.surface_materials {
                                through_surfaces(crossed_2d(world, &ray), owner, |entity| loss(entity, blocked))
                            } else {
                                query_2d(world, &ray, owner).then_some(blocked)
                            }
                        })
                }
                #[cfg(not(feature = "physics-2d"))]
                {
                    None
                }
            }
            AudioGeometryDimension::ThreeD => {
                #[cfg(feature = "physics-3d")]
                {
                    physics_3d.as_deref().map(|world| {
                        if ray.options.surface_materials {
                            through_surfaces(crossed_3d(world, &ray), owner, |entity| loss(entity, blocked))
                        } else {
                            query_3d(world, &ray, owner).then_some(blocked)
                        }
                    })
                }
                #[cfg(not(feature = "physics-3d"))]
                {
                    None
                }
            }
        }
    });
}

/// The loss of everything a ray crossed, an entity with several colliders or
/// faces once, and the listener's own collider not at all. `None` when clear.
fn through_surfaces(
    hits: Vec<Entity>,
    listener: Option<Entity>,
    mut loss: impl FnMut(Entity) -> AudioOcclusion,
) -> Option<AudioOcclusion> {
    let mut crossed: Vec<Entity> = Vec::new();
    let mut total = None;
    for entity in hits {
        if Some(entity) == listener || crossed.contains(&entity) {
            continue;
        }
        crossed.push(entity);
        let surface = loss(entity);
        total = Some(total.map_or(surface, |so_far| accumulate(so_far, surface)));
    }
    total
}

/// The direction, length, and filter of a ray. `None` when it cannot hit.
#[cfg(feature = "physics-3d")]
fn ray_3d(ray: &GeometryRay) -> Option<(glam::Vec3, f32, acacia_physics3d::queries::PhysicsQueryFilter3D)> {
    use acacia_ecs::PhysicsLayerMask;
    use acacia_physics3d::queries::{PhysicsQueryFilter3D, QueryTriggerMode3D};
    let delta = ray.source.as_dvec3() - ray.listener.as_dvec3();
    let distance = delta.length();
    if distance <= f64::from(f32::EPSILON) || ray.options.layer_mask == 0 {
        return None;
    }
    let direction = (delta / distance).as_vec3();
    let distance = distance.min(f64::from(f32::MAX)) as f32;
    let trigger_mode = if ray.options.include_triggers {
        QueryTriggerMode3D::Collide
    } else {
        QueryTriggerMode3D::Ignore
    };
    let mut filter = PhysicsQueryFilter3D::default()
        .with_layers(PhysicsLayerMask::new(ray.options.layer_mask))
        .with_trigger_mode(trigger_mode)
        .with_hit_backfaces(true);
    filter.ignore = ray.source_entity;
    Some((direction, distance, filter))
}

#[cfg(feature = "physics-3d")]
fn query_3d(world: &acacia_physics3d::PhysicsWorld3D, ray: &GeometryRay, listener: Option<Entity>) -> bool {
    let Some((direction, distance, filter)) = ray_3d(ray) else {
        return false;
    };
    // The query filter ignores the source. Skip a listener's own collider too,
    // without losing a wall behind it. Physics owns these temporary hit buffers.
    if listener.is_some() {
        world
            .raycast_all(ray.listener.to_script(), direction.to_script(), distance, filter)
            .iter()
            .any(|hit| Some(hit.entity) != listener)
    } else {
        world
            .raycast(ray.listener.to_script(), direction.to_script(), distance, filter)
            .is_some()
    }
}

#[cfg(feature = "physics-3d")]
fn crossed_3d(world: &acacia_physics3d::PhysicsWorld3D, ray: &GeometryRay) -> Vec<Entity> {
    let Some((direction, distance, filter)) = ray_3d(ray) else {
        return Vec::new();
    };
    world
        .raycast_all(ray.listener.to_script(), direction.to_script(), distance, filter)
        .iter()
        .map(|hit| hit.entity)
        .collect()
}

/// The origin, direction, length, and filter of a ray. `None` when it cannot hit.
#[cfg(feature = "physics-2d")]
fn ray_2d(ray: &GeometryRay) -> Option<(glam::Vec2, glam::Vec2, f32, acacia_physics2d::PhysicsQueryFilter2D)> {
    use acacia_ecs::PhysicsLayerMask;
    use acacia_physics2d::{PhysicsQueryFilter2D, QueryTriggerMode2D};
    let origin = ray.listener.truncate();
    let delta = ray.source.truncate().as_dvec2() - origin.as_dvec2();
    let distance = delta.length();
    if distance <= f64::from(f32::EPSILON) || ray.options.layer_mask == 0 {
        return None;
    }
    let direction = (delta / distance).as_vec2();
    let distance = distance.min(f64::from(f32::MAX)) as f32;
    let trigger_mode = if ray.options.include_triggers {
        QueryTriggerMode2D::Collide
    } else {
        QueryTriggerMode2D::Ignore
    };
    let mut filter = PhysicsQueryFilter2D::default()
        .with_layers(PhysicsLayerMask::new(ray.options.layer_mask))
        .with_trigger_mode(trigger_mode);
    filter.ignore = ray.source_entity;
    Some((origin, direction, distance, filter))
}

#[cfg(feature = "physics-2d")]
fn query_2d(world: &acacia_physics2d::PhysicsWorld2D, ray: &GeometryRay, listener: Option<Entity>) -> bool {
    let Some((origin, direction, distance, filter)) = ray_2d(ray) else {
        return false;
    };
    if listener.is_some() {
        world
            .raycast_all(origin.to_script(), direction.to_script(), distance, filter)
            .iter()
            .any(|hit| Some(hit.entity) != listener)
    } else {
        world
            .raycast(origin.to_script(), direction.to_script(), distance, filter)
            .is_some()
    }
}

#[cfg(feature = "physics-2d")]
fn crossed_2d(world: &acacia_physics2d::PhysicsWorld2D, ray: &GeometryRay) -> Vec<Entity> {
    let Some((origin, direction, distance, filter)) = ray_2d(ray) else {
        return Vec::new();
    };
    world
        .raycast_all(origin.to_script(), direction.to_script(), distance, filter)
        .iter()
        .map(|hit| hit.entity)
        .collect()
}

#[cfg(test)]
#[path = "../tests/plugin/geometry_surfaces.rs"]
pub(crate) mod tests;

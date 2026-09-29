use crate::state::geometry::GeometryRay;
use crate::{AudioState, GeometryDimension};
use acacia_app::Time;
use acacia_ecs::{Res, ResMut};

pub(super) fn update(
    audio: Option<ResMut<'_, AudioState>>,
    time: Option<Res<'_, Time>>,
    listeners: Res<'_, super::listener_sync::ListenerSync>,
    #[cfg(feature = "physics-2d")] physics_2d: Option<Res<'_, acacia_physics2d::PhysicsWorlds2D>>,
    #[cfg(feature = "physics-3d")] physics_3d: Option<Res<'_, acacia_physics3d::PhysicsWorld3D>>,
) {
    let Some(mut audio) = audio else { return };
    audio.update_geometry_occlusion(time.map_or(0.0, |value| value.delta_secs()), |ray| {
        let owner = listeners.owner(ray.listener_index);
        match ray.options.dimension {
            GeometryDimension::TwoD => {
                #[cfg(feature = "physics-2d")]
                {
                    physics_2d
                        .as_deref()
                        .and_then(|worlds| worlds.get(acacia_physics2d::WorldId2D::default()))
                        .map(|world| query_2d(world, &ray, owner))
                }
                #[cfg(not(feature = "physics-2d"))]
                {
                    None
                }
            }
            GeometryDimension::ThreeD => {
                #[cfg(feature = "physics-3d")]
                {
                    physics_3d
                        .as_deref()
                        .map(|world| query_3d(world, &ray, owner))
                }
                #[cfg(not(feature = "physics-3d"))]
                {
                    None
                }
            }
        }
    });
}

#[cfg(feature = "physics-3d")]
fn query_3d(
    world: &acacia_physics3d::PhysicsWorld3D,
    ray: &GeometryRay,
    listener: Option<acacia_core::Entity>,
) -> bool {
    use acacia_physics3d::queries::{PhysicsQueryFilter3D, QueryTriggerMode3D};
    let delta = ray.source.as_dvec3() - ray.listener.as_dvec3();
    let distance = delta.length();
    if distance <= f64::from(f32::EPSILON) || ray.options.layer_mask == 0 {
        return false;
    }
    let direction = (delta / distance).as_vec3();
    let distance = distance.min(f64::from(f32::MAX)) as f32;
    let filter = PhysicsQueryFilter3D {
        layer_mask: ray.options.layer_mask,
        trigger_mode: if ray.options.include_triggers {
            QueryTriggerMode3D::Collide
        } else {
            QueryTriggerMode3D::Ignore
        },
        hit_backfaces: true,
        ignore_entity: ray.source_entity,
    };
    // The query filter ignores the source. Skip a listener's own collider too,
    // without losing a wall behind it. Physics owns these temporary hit buffers.
    if listener.is_some() {
        world
            .raycast_all_query(ray.listener, direction, distance, filter)
            .iter()
            .any(|hit| Some(hit.entity) != listener)
    } else {
        world
            .raycast_query(ray.listener, direction, distance, filter)
            .is_some()
    }
}

#[cfg(feature = "physics-2d")]
fn query_2d(
    world: &acacia_physics2d::PhysicsWorld2D,
    ray: &GeometryRay,
    listener: Option<acacia_core::Entity>,
) -> bool {
    use acacia_physics2d::{PhysicsQuery2D, QueryTriggerMode2D};
    let origin = ray.listener.truncate();
    let delta = ray.source.truncate().as_dvec2() - origin.as_dvec2();
    let distance = delta.length();
    if distance <= f64::from(f32::EPSILON) || ray.options.layer_mask == 0 {
        return false;
    }
    let direction = (delta / distance).as_vec2();
    let distance = distance.min(f64::from(f32::MAX)) as f32;
    let filter = PhysicsQuery2D {
        layers: Some(ray.options.layer_mask),
        trigger_mode: if ray.options.include_triggers {
            QueryTriggerMode2D::Collide
        } else {
            QueryTriggerMode2D::Ignore
        },
        ignore: ray.source_entity,
    };
    if listener.is_some() {
        world
            .raycast_all(origin, direction, distance, filter)
            .iter()
            .any(|hit| Some(hit.entity) != listener)
    } else {
        world.raycast(origin, direction, distance, filter).is_some()
    }
}

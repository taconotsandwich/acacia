//! Obstacle shape descriptors and conservative carving volumes.

use crate::resources::{Avoidance3D, NavigationWorld3D};
use acacia_core::{Entity, Resource, Vector3};
use acacia_ecs::system::param::{Res, ResMut};
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::component::{NavObstacleError, positive_shape};
use acacia_navigation::geometry::{circle_footprint, rounded_box_footprint};
use glam::{Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};

mod shared;

pub use shared::{ObservedNavigationObstacle, ObstacleVolume};

/// Geometric shape of a dynamic navmesh obstacle. Box and cylinder are the
/// only shapes supported by the carving pipeline.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case")]
#[non_exhaustive]
pub enum ObstacleShape3D {
    /// Axis-aligned box obstacle defined by half-extents.
    #[non_exhaustive]
    Box {
        /// Half-extents along (x, y, z).
        half_extents: Vector3,
    },
    /// Vertical cylinder obstacle.
    #[non_exhaustive]
    Cylinder {
        /// Cylinder radius.
        radius: f32,
        /// Cylinder height.
        height: f32,
    },
}

impl ObstacleShape3D {
    /// A box of `half_extents` along the node's axes.
    pub fn box_shape(half_extents: Vector3) -> Self {
        Self::Box { half_extents }
    }

    /// A cylinder along the vertical axis, its middle on the node.
    pub fn cylinder(radius: f32, height: f32) -> Self {
        Self::Cylinder { radius, height }
    }

    /// Whether every dimension is finite and positive.
    pub(crate) fn check(&self) -> Result<(), NavObstacleError> {
        match self {
            Self::Box { half_extents } => {
                positive_shape("half_extents", &[half_extents.x, half_extents.y, half_extents.z])
            }
            Self::Cylinder { radius, height } => {
                positive_shape("radius", &[*radius])?;
                positive_shape("height", &[*height])
            }
        }
    }
}

impl Default for ObstacleShape3D {
    fn default() -> Self {
        Self::Box {
            half_extents: Vector3::splat(0.5),
        }
    }
}

/// Compute the conservative XZ footprint of an obstacle, expanded by
/// `agent_radius`, alongside its world-space Y extent.
/// Returns one or more [`ObstacleVolume`]s ready to be fed to the carving
/// pipeline.
///
/// For boxes the XZ component is a rotated rectangle with quarter-circle
/// corners (rounded by `agent_radius`), and the Y extent is the
/// rotated-AABB Y span so off-axis rotations still cover the box's full
/// vertical reach. For cylinders the XZ component is a 16-gon
/// approximation of the expanded disc, and the Y extent is centered on
/// `transform_pos.y` (`pos.y +/- height/2`).
///
/// Returning a `Vec<ObstacleVolume>` keeps the door open for future shape
/// types that decompose into multiple convex pieces; today's box and
/// cylinder both return a single volume.
#[doc(hidden)]
pub fn obstacle_footprint(
    shape: &ObstacleShape3D,
    transform_pos: Vec3,
    transform_rot: Quat,
    agent_radius: f32,
) -> Vec<ObstacleVolume> {
    let agent_radius = agent_radius.max(0.0);
    match *shape {
        ObstacleShape3D::Box { half_extents } => {
            let footprint_xz = rounded_box_footprint(
                Vec2::new(transform_pos.x, transform_pos.z),
                Vec2::new(half_extents.x.max(0.0), half_extents.z.max(0.0)),
                yaw_from_quat(transform_rot),
                agent_radius,
            );
            let (y_min, y_max) = rotated_box_y_extent(
                transform_pos.y,
                Vec3::new(
                    half_extents.x.max(0.0),
                    half_extents.y.max(0.0),
                    half_extents.z.max(0.0),
                ),
                transform_rot,
            );
            vec![ObstacleVolume {
                footprint_xz,
                y_min,
                y_max,
            }]
        }
        ObstacleShape3D::Cylinder { radius, height } => {
            let footprint_xz = circle_footprint(
                Vec2::new(transform_pos.x, transform_pos.z),
                radius.max(0.0) + agent_radius,
            );
            let half_h = height.max(0.0) * 0.5;
            vec![ObstacleVolume {
                footprint_xz,
                y_min: transform_pos.y - half_h,
                y_max: transform_pos.y + half_h,
            }]
        }
    }
}

/// World-space Y extent of an OBB centered at `center_y` with the given
/// half-extents and rotation. Computes the rotated AABB on the Y axis by
/// projecting the eight box corners and taking min/max. Returns
/// `(y_min, y_max)`.
fn rotated_box_y_extent(center_y: f32, half_extents: Vec3, rot: Quat) -> (f32, f32) {
    let mut y_min = f32::INFINITY;
    let mut y_max = f32::NEG_INFINITY;
    for ix in [-1.0_f32, 1.0] {
        for iy in [-1.0_f32, 1.0] {
            for iz in [-1.0_f32, 1.0] {
                let local = Vec3::new(ix * half_extents.x, iy * half_extents.y, iz * half_extents.z);
                let world_y = (rot * local).y + center_y;
                if world_y < y_min {
                    y_min = world_y;
                }
                if world_y > y_max {
                    y_max = world_y;
                }
            }
        }
    }
    if !y_min.is_finite() || !y_max.is_finite() {
        (center_y, center_y)
    } else {
        (y_min, y_max)
    }
}

/// Extract the rotation about the world Y axis from a quaternion. Used to
/// project a 3D obstacle orientation onto the XZ plane.
fn yaw_from_quat(q: Quat) -> f32 {
    // For a unit quaternion (x, y, z, w) the rotation about Y in the YXZ
    // intrinsic order is:
    //   yaw = atan2(2*(w*y + x*z), 1 - 2*(y^2 + x^2))
    // We use the standard glam atan2 form that matches the right-handed
    // convention used elsewhere in the engine.
    let sin_y = 2.0 * (q.w * q.y + q.x * q.z);
    let cos_y = 1.0 - 2.0 * (q.y * q.y + q.x * q.x);
    sin_y.atan2(cos_y)
}

#[cfg(test)]
#[path = "tests/obstacle/mod.rs"]
mod tests;

/// Owned observations accumulated by every installed dimension for one tick.
#[derive(Default)]
pub struct NavigationObstacleObservations {
    obstacles: Vec<Box<dyn ObservedNavigationObstacle + Send + Sync>>,
}

impl Resource for NavigationObstacleObservations {}

impl NavigationObstacleObservations {
    pub fn append<T>(&mut self, obstacles: Vec<T>)
    where
        T: ObservedNavigationObstacle + Send + Sync + 'static,
    {
        self.obstacles.extend(
            obstacles
                .into_iter()
                .map(|obstacle| Box::new(obstacle) as Box<dyn ObservedNavigationObstacle + Send + Sync>),
        );
    }

    fn clear(&mut self) {
        self.obstacles.clear();
    }

    fn as_refs(&self) -> Vec<&dyn ObservedNavigationObstacle> {
        self.obstacles
            .iter()
            .map(|obstacle| obstacle.as_ref() as &dyn ObservedNavigationObstacle)
            .collect()
    }
}

/// Clear the previous tick before dimension-owned obstacle collectors rebuild it.
pub fn reset_navigation_obstacles_system(
    mut observations: ResMut<NavigationObstacleObservations>,
    mut avoidance: ResMut<Avoidance3D>,
) {
    observations.clear();
    avoidance.simulation.clear_static_obstacles();
}

/// Apply every installed dimension's observations in one carving pass.
pub fn apply_navigation_obstacles_system(
    observations: Res<NavigationObstacleObservations>,
    mut nav_world: ResMut<NavigationWorld3D>,
) {
    update_nav_mesh_obstacles_3d(&observations.as_refs(), &mut nav_world);
}

/// Apply movement invalidation and carving for observations from any dimension.
pub fn update_nav_mesh_obstacles_3d(
    observations: &[&dyn ObservedNavigationObstacle],
    nav_world: &mut NavigationWorld3D,
) {
    let mut seen: Vec<Entity> = Vec::new();
    let mut any_moved = false;

    for obstacle in observations {
        let entity = obstacle.entity();
        seen.push(entity);
        let position = obstacle.navigation_position();
        let previous = nav_world.obstacle_last_positions.insert(entity, position);
        if let Some(previous_position) = previous {
            let moved = position.distance(previous_position);
            if moved > obstacle.carve_move_threshold() {
                any_moved = true;
                if !obstacle.carve_enabled() {
                    tracing::debug!(
                        "obstacle {:?} moved {:.3} m but carve is disabled; skipping navmesh dirty flag",
                        entity,
                        moved
                    );
                } else {
                    tracing::debug!(
                        "obstacle {:?} moved {:.3} m (> {:.3}); marking navmesh dirty",
                        entity,
                        moved,
                        obstacle.carve_move_threshold()
                    );
                }
            }
        } else if obstacle.carve_enabled() {
            any_moved = true;
        }
    }

    let stale: Vec<Entity> = nav_world
        .obstacle_last_positions
        .keys()
        .copied()
        .filter(|entity| !seen.contains(entity))
        .collect();
    if !stale.is_empty() {
        any_moved = true;
    }
    for entity in stale {
        nav_world.obstacle_last_positions.remove(&entity);
    }

    if any_moved {
        nav_world.mark_all_nav_meshes_dirty();
    }

    let dirty = nav_world.take_dirty_nav_meshes();
    if dirty.is_empty() {
        return;
    }
    let radius_lookup: Vec<(NavAgentTypeId, f32)> = nav_world
        .agent_types()
        .iter()
        .map(|agent_type| (agent_type.id, agent_type.radius))
        .collect();

    for agent_type_id in dirty {
        let agent_radius = radius_lookup
            .iter()
            .find(|(id, _)| *id == agent_type_id)
            .map(|(_, radius)| *radius)
            .unwrap_or(0.5);
        let mut volumes: Vec<ObstacleVolume> = Vec::with_capacity(observations.len());
        for obstacle in observations {
            for volume in obstacle.carving_volumes(agent_radius) {
                if volume.footprint_xz.len() >= 3 {
                    volumes.push(volume);
                }
            }
        }

        if volumes.is_empty() {
            nav_world.clear_carved(agent_type_id);
        } else {
            nav_world.recarve(agent_type_id, &volumes);
        }
    }
}

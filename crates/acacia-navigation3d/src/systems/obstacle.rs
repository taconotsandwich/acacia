//! 3D obstacle collection for the shared carving coordinator.

use acacia_core::Entity;
use acacia_ecs::system::param::{Query, ResMut};
use acacia_ecs::{Active, GlobalTransform3D};
use acacia_navigation_core::NavigationObstacleObservations;
use acacia_navigation_core::obstacle::ObservedNavigationObstacle;
use glam::{Vec2, Vec3};

pub use acacia_navigation_core::systems::update_nav_mesh_obstacles;

use crate::components::NavMeshObstacle3D;
use crate::obstacle::{ObstacleShape3D, ObstacleVolume, obstacle_footprint};
use crate::rvo::RvoSimulation;

pub type ObstacleQuery3D<'w> = Query<
    'w,
    (
        Entity,
        &'static NavMeshObstacle3D,
        &'static GlobalTransform3D,
    ),
    Active,
>;

/// Owned 3D obstacle observation passed to the shared carving coordinator.
pub struct ObservedObstacle3D {
    entity: Entity,
    obstacle: NavMeshObstacle3D,
    position: Vec3,
    rotation: glam::Quat,
}

impl ObservedNavigationObstacle for ObservedObstacle3D {
    fn entity(&self) -> Entity {
        self.entity
    }

    fn navigation_position(&self) -> Vec3 {
        self.position
    }

    fn carve_enabled(&self) -> bool {
        self.obstacle.carve
    }

    fn carve_move_threshold(&self) -> f32 {
        self.obstacle.carve_move_threshold
    }

    fn carving_volumes(&self, agent_radius: f32) -> Vec<ObstacleVolume> {
        if !self.obstacle.carve {
            return Vec::new();
        }
        obstacle_footprint(
            &self.obstacle.shape,
            self.position,
            self.rotation,
            agent_radius,
        )
    }
}

/// Collect 3D obstacles and queue them for the shared carving pass.
pub fn nav_mesh_obstacle_system(
    obstacles: ObstacleQuery3D<'_>,
    mut observations: ResMut<NavigationObstacleObservations>,
    mut rvo: ResMut<RvoSimulation>,
) {
    let observed = collect_nav_mesh_obstacles_3d(obstacles, &mut rvo);
    observations.append(observed);
}

/// Collect 3D obstacle state and refresh its RVO wall segments.
pub fn collect_nav_mesh_obstacles_3d(
    obstacles: ObstacleQuery3D<'_>,
    rvo: &mut RvoSimulation,
) -> Vec<ObservedObstacle3D> {
    let mut observed = Vec::new();
    for (entity, obstacle, transform) in obstacles.iter() {
        for (start, end) in footprint_segments(transform.position, &obstacle.shape) {
            rvo.add_static_obstacle(start, end);
        }
        observed.push(ObservedObstacle3D {
            entity,
            obstacle: obstacle.clone(),
            position: transform.position,
            rotation: transform.rotation,
        });
    }
    observed
}

fn footprint_segments(center: Vec3, shape: &ObstacleShape3D) -> Vec<(Vec2, Vec2)> {
    let (half_x, half_z) = match *shape {
        ObstacleShape3D::Box { half_extents } => (half_extents.x, half_extents.z),
        ObstacleShape3D::Cylinder { radius, .. } => (radius, radius),
    };
    let min = Vec2::new(center.x - half_x, center.z - half_z);
    let max = Vec2::new(center.x + half_x, center.z + half_z);
    vec![
        (Vec2::new(min.x, min.y), Vec2::new(max.x, min.y)),
        (Vec2::new(max.x, min.y), Vec2::new(max.x, max.y)),
        (Vec2::new(max.x, max.y), Vec2::new(min.x, max.y)),
        (Vec2::new(min.x, max.y), Vec2::new(min.x, min.y)),
    ]
}

#[cfg(test)]
#[path = "../tests/systems/obstacle/mod.rs"]
mod tests;

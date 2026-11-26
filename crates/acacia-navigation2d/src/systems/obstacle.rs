use acacia_core::Entity;
use acacia_ecs::system::param::{Query, ResMut};
use acacia_ecs::{Active, GlobalTransform2D};
use acacia_navigation::geometry::{circle_footprint, rounded_box_footprint};
use acacia_navigation::rvo::RvoSimulation;
use glam::Vec2;

use crate::world::Avoidance2D;
use crate::{NavMeshObstacle2D, ObstacleShape2D};

pub type ObstacleQuery2D<'w> = Query<
    'w,
    (
        Entity,
        &'static NavMeshObstacle2D,
        &'static GlobalTransform2D,
    ),
    Active,
>;

pub struct ObservedObstacle2D {
    entity: Entity,
    obstacle: NavMeshObstacle2D,
    position: Vec2,
}

/// Rebuild the 2D obstacle walls of the 2D avoidance simulation.
pub fn nav_mesh_obstacle_system_2d(
    obstacles: ObstacleQuery2D<'_>,
    mut avoidance: ResMut<Avoidance2D>,
) {
    avoidance.simulation.clear_static_obstacles();
    collect_nav_mesh_obstacles_2d(obstacles, &mut avoidance.simulation);
}

impl ObservedObstacle2D {
    pub fn entity(&self) -> Entity {
        self.entity
    }

    pub fn navigation_position(&self) -> Vec2 {
        self.position
    }

    pub fn carve_enabled(&self) -> bool {
        self.obstacle.carve
    }

    pub fn carve_move_threshold(&self) -> f32 {
        self.obstacle.carve_move_threshold
    }

    /// The XY outline this obstacle carves for an agent of `agent_radius`,
    /// or nothing when it does not carve.
    pub fn carving_footprint(&self, agent_radius: f32) -> Vec<Vec2> {
        if !self.obstacle.carve {
            return Vec::new();
        }
        match &self.obstacle.shape {
            ObstacleShape2D::Box { half_extents } => {
                rounded_box_footprint(self.position, *half_extents, 0.0, agent_radius.max(0.0))
            }
            ObstacleShape2D::Circle { radius } => {
                circle_footprint(self.position, radius.max(0.0) + agent_radius.max(0.0))
            }
        }
    }
}

/// Collect 2D obstacle state and add its walls to `rvo`.
pub fn collect_nav_mesh_obstacles_2d(
    obstacles: ObstacleQuery2D<'_>,
    rvo: &mut RvoSimulation,
) -> Vec<ObservedObstacle2D> {
    let mut observed = Vec::new();
    for (entity, obstacle, transform) in obstacles.iter() {
        for (start, end) in footprint_segments(transform.position, &obstacle.shape) {
            rvo.add_static_obstacle(start, end);
        }
        observed.push(ObservedObstacle2D {
            entity,
            obstacle: obstacle.clone(),
            position: transform.position,
        });
    }
    observed
}

fn footprint_segments(center: Vec2, shape: &ObstacleShape2D) -> [(Vec2, Vec2); 4] {
    let half_extents = match *shape {
        ObstacleShape2D::Box { half_extents } => half_extents,
        ObstacleShape2D::Circle { radius } => Vec2::splat(radius),
    };
    let min = center - half_extents;
    let max = center + half_extents;
    [
        (Vec2::new(min.x, min.y), Vec2::new(max.x, min.y)),
        (Vec2::new(max.x, min.y), Vec2::new(max.x, max.y)),
        (Vec2::new(max.x, max.y), Vec2::new(min.x, max.y)),
        (Vec2::new(min.x, max.y), Vec2::new(min.x, min.y)),
    ]
}

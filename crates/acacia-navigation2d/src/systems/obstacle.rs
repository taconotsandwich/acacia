use acacia_core::Entity;
use acacia_core::engine::ToGlam;
use acacia_ecs::system::param::{Query, ResMut};
use acacia_ecs::{Active, WorldTransform2D};
use acacia_navigation::geometry::{self, PolygonWithHoles};
use acacia_navigation::rvo::RvoSimulation;
use glam::Vec2;

use crate::NavMeshObstacle2D;
use crate::world::{Avoidance2D, NavigationWorld2D};

pub type ObstacleQuery2D<'w> =
    Query<'w, (Entity, &'static NavMeshObstacle2D, Option<&'static WorldTransform2D>), Active>;

#[derive(Clone, Debug)]
pub struct ObservedObstacle2D {
    entity: Entity,
    obstacle: NavMeshObstacle2D,
    transform: WorldTransform2D,
}

/// Rebuild the 2D obstacle walls of the 2D avoidance simulation.
pub fn nav_mesh_obstacle_system_2d(
    obstacles: ObstacleQuery2D<'_>,
    mut avoidance: ResMut<Avoidance2D>,
    mut nav_world: ResMut<NavigationWorld2D>,
) {
    avoidance.simulation.clear_static_obstacles();
    let observations = collect_nav_mesh_obstacles_2d(obstacles, &mut avoidance.simulation);
    update_nav_mesh_obstacles_2d(&observations, &mut nav_world);
}

impl ObservedObstacle2D {
    pub fn entity(&self) -> Entity {
        self.entity
    }

    pub fn navigation_position(&self) -> Vec2 {
        self.transform.position().to_glam()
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
        let points = crate::collect::obstacle_points(&self.obstacle, self.transform.to_matrix().to_glam());
        if agent_radius <= 0.0 {
            return points;
        }
        let mut closed = points.clone();
        if let Some(&first) = points.first() {
            closed.push(first);
        }
        let mut shapes = geometry::stroke_polyline(&closed, agent_radius);
        shapes.push(PolygonWithHoles::simple(points));
        geometry::union(&shapes)
            .into_iter()
            .next()
            .map_or_else(Vec::new, |shape| shape.outer)
    }

    fn changed_since(&self, previous: &Self) -> bool {
        self.obstacle != previous.obstacle
            || self.transform.rotation() != previous.transform.rotation()
            || self.transform.scale() != previous.transform.scale()
            || self.navigation_position().distance(previous.navigation_position())
                > self.carve_move_threshold().max(0.0)
    }
}

/// Take `observations` into the carving obstacles of `nav_world` and carve
/// every loaded navmesh they changed. An agent type whose carve already
/// follows the obstacles is left alone: its footprints are not built.
pub fn update_nav_mesh_obstacles_2d(observations: &[ObservedObstacle2D], nav_world: &mut NavigationWorld2D) {
    let known = nav_world.obstacles.len();
    nav_world.obstacles.retain(|entity, _| {
        observations
            .iter()
            .any(|obstacle| obstacle.entity == *entity && obstacle.carve_enabled())
    });
    let mut changed = nav_world.obstacles.len() != known;
    for obstacle in observations.iter().filter(|obstacle| obstacle.carve_enabled()) {
        if nav_world
            .obstacles
            .get(&obstacle.entity)
            .is_none_or(|previous| obstacle.changed_since(previous))
        {
            nav_world.obstacles.insert(obstacle.entity, obstacle.clone());
            changed = true;
        }
    }
    if changed {
        nav_world.carve_current.clear();
    }
    let stale: Vec<_> = nav_world
        .loaded_agent_types()
        .into_iter()
        .filter(|id| !nav_world.carve_current.contains(id))
        .collect();
    if stale.is_empty() {
        return;
    }
    let mut obstacles: Vec<_> = nav_world.obstacles.values().collect();
    obstacles.sort_by_key(|obstacle| obstacle.entity);
    let updates: Vec<_> = stale
        .into_iter()
        .map(|id| {
            let radius = nav_world.agent_radius(id);
            (
                id,
                obstacles
                    .iter()
                    .map(|obstacle| obstacle.carving_footprint(radius))
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    for (id, footprints) in updates {
        nav_world.recarve(id, &footprints);
        nav_world.carve_current.insert(id);
    }
}

/// Collect 2D obstacle state and add its walls to `rvo`.
pub fn collect_nav_mesh_obstacles_2d(
    obstacles: ObstacleQuery2D<'_>,
    rvo: &mut RvoSimulation,
) -> Vec<ObservedObstacle2D> {
    let mut observed = Vec::new();
    for (entity, obstacle, transform) in obstacles.iter() {
        let transform = transform.copied().unwrap_or_default();
        let points = crate::collect::obstacle_points(obstacle, transform.to_matrix().to_glam());
        for (&start, &end) in points.iter().zip(points.iter().cycle().skip(1)).take(points.len()) {
            rvo.add_static_obstacle(start, end);
        }
        observed.push(ObservedObstacle2D {
            entity,
            obstacle: obstacle.clone(),
            transform,
        });
    }
    observed
}

#[cfg(test)]
#[path = "../tests/systems/obstacle.rs"]
mod tests;

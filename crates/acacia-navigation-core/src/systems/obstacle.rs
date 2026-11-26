//! Shared dynamic-obstacle reset and carving coordination.

use acacia_core::{Entity, Resource};
use acacia_ecs::system::param::{Res, ResMut};

use crate::obstacle::{ObservedNavigationObstacle, ObstacleVolume};
use crate::resources::NavigationWorld;
use acacia_navigation::rvo::RvoSimulation;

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
        self.obstacles.extend(obstacles.into_iter().map(|obstacle| {
            Box::new(obstacle) as Box<dyn ObservedNavigationObstacle + Send + Sync>
        }));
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
    mut rvo: ResMut<RvoSimulation>,
) {
    observations.clear();
    rvo.clear_static_obstacles();
}

/// Apply every installed dimension's observations in one carving pass.
pub fn apply_navigation_obstacles_system(
    observations: Res<NavigationObstacleObservations>,
    mut nav_world: ResMut<NavigationWorld>,
) {
    update_nav_mesh_obstacles(&observations.as_refs(), &mut nav_world);
}

/// Apply movement invalidation and carving for observations from any dimension.
pub fn update_nav_mesh_obstacles(
    observations: &[&dyn ObservedNavigationObstacle],
    nav_world: &mut NavigationWorld,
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
        nav_world.mark_all_navmeshes_dirty();
    }

    let dirty = nav_world.take_dirty_navmeshes();
    if dirty.is_empty() {
        return;
    }
    let radius_lookup: Vec<(u32, f32)> = nav_world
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

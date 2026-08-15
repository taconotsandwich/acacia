use acacia_ecs::system::param::ResMut;
use acacia_navigation2d::{collect_nav_mesh_obstacles_2d, ObstacleQuery2D};
use acacia_navigation3d::systems::{
    collect_nav_mesh_obstacles_3d, update_nav_mesh_obstacles, ObstacleQuery3D,
};
use acacia_navigation_core::obstacle::ObservedNavigationObstacle;

use crate::{NavigationWorld, RvoSimulation};

pub fn nav_mesh_obstacle_system(
    obstacles_3d: ObstacleQuery3D<'_>,
    obstacles_2d: ObstacleQuery2D<'_>,
    mut nav_world: ResMut<NavigationWorld>,
    mut rvo: ResMut<RvoSimulation>,
) {
    rvo.clear_static_obstacles();
    let observed_3d = collect_nav_mesh_obstacles_3d(obstacles_3d, &mut rvo);
    let observed_2d = collect_nav_mesh_obstacles_2d(obstacles_2d, &mut rvo);
    let observations = observed_3d
        .iter()
        .map(|obstacle| obstacle as &dyn ObservedNavigationObstacle)
        .chain(
            observed_2d
                .iter()
                .map(|obstacle| obstacle as &dyn ObservedNavigationObstacle),
        )
        .collect::<Vec<_>>();
    update_nav_mesh_obstacles(&observations, &mut nav_world);
}

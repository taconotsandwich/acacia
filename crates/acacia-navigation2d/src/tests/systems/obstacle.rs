use acacia_core::engine::EntityBits;
use acacia_core::engine::ToScript;
use acacia_ecs::Transform2D;
use acacia_navigation::agent_type::NavAgentTypeId;

use super::*;
use crate::nav_mesh::NavMesh2D;

const AGENT: NavAgentTypeId = NavAgentTypeId::new(0);
const FIRST: Vec2 = Vec2::new(3.0, 3.0);
const SECOND: Vec2 = Vec2::new(7.0, 7.0);

/// One square from the origin to `(10, 10)`.
fn floor(agent: NavAgentTypeId) -> NavMesh2D {
    let outline = vec![
        Vec2::ZERO,
        Vec2::new(10.0, 0.0),
        Vec2::splat(10.0),
        Vec2::new(0.0, 10.0),
    ];
    NavMesh2D::from_convex_polygons(agent, &[(outline, 0)]).expect("the floor is a valid mesh")
}

/// A carving unit box at `position`.
fn observed(index: u32, position: Vec2) -> ObservedObstacle2D {
    ObservedObstacle2D {
        entity: Entity::new(index, 1),
        obstacle: NavMeshObstacle2D::default(),
        transform: Transform2D::identity()
            .with_local_position(position.to_script())
            .to_world(),
    }
}

fn walkable(world: &NavigationWorld2D, agent: NavAgentTypeId, point: Vec2) -> bool {
    world.sample_position(point.to_script(), 0.1, agent).is_some()
}

fn carved_floor() -> NavigationWorld2D {
    let mut world = NavigationWorld2D::new();
    world.load_nav_mesh(AGENT, floor(AGENT));
    update_nav_mesh_obstacles_2d(&[observed(1, FIRST)], &mut world);
    world
}

#[test]
fn standing_obstacles_carve_an_agent_type_once() {
    let mut world = carved_floor();
    assert!(!walkable(&world, AGENT, FIRST));
    assert_eq!(world.nav_mesh_generation(AGENT), 2);
    assert!(world.carve_current.contains(&AGENT));

    update_nav_mesh_obstacles_2d(&[observed(1, FIRST)], &mut world);

    assert!(!walkable(&world, AGENT, FIRST));
    assert_eq!(world.nav_mesh_generation(AGENT), 2);
    assert!(world.carve_current.contains(&AGENT));
}

#[test]
fn a_cleared_carve_is_made_again_from_the_standing_obstacles() {
    let mut world = carved_floor();
    world.clear_carved(AGENT);
    assert!(walkable(&world, AGENT, FIRST));

    update_nav_mesh_obstacles_2d(&[observed(1, FIRST)], &mut world);

    assert!(!walkable(&world, AGENT, FIRST));
}

#[test]
fn a_carve_of_other_footprints_is_replaced_by_the_standing_obstacles() {
    let mut world = carved_floor();
    let other = vec![SECOND, SECOND + Vec2::X, SECOND + Vec2::ONE, SECOND + Vec2::Y];
    world.recarve(AGENT, &[other]);
    assert!(walkable(&world, AGENT, FIRST));

    update_nav_mesh_obstacles_2d(&[observed(1, FIRST)], &mut world);

    assert!(!walkable(&world, AGENT, FIRST));
    assert!(walkable(&world, AGENT, SECOND + Vec2::splat(0.5)));
}

#[test]
fn a_nav_mesh_loaded_over_a_carved_one_is_carved_by_the_standing_obstacles() {
    let mut world = carved_floor();
    world.load_nav_mesh(AGENT, floor(AGENT));
    assert!(walkable(&world, AGENT, FIRST));

    update_nav_mesh_obstacles_2d(&[observed(1, FIRST)], &mut world);

    assert!(!walkable(&world, AGENT, FIRST));
}

#[test]
fn a_nav_mesh_loaded_for_another_agent_type_is_carved_without_carving_the_first_again() {
    let mut world = carved_floor();
    let other = NavAgentTypeId::new(1);
    world.load_nav_mesh(other, floor(other));

    update_nav_mesh_obstacles_2d(&[observed(1, FIRST)], &mut world);

    assert!(!walkable(&world, other, FIRST));
    assert_eq!(world.nav_mesh_generation(other), 2);
    assert_eq!(world.nav_mesh_generation(AGENT), 2);
}

#[test]
fn an_unloaded_agent_type_has_no_current_carve() {
    let mut world = carved_floor();

    world.unload_nav_mesh(AGENT);

    assert!(world.carve_current.is_empty());
}

#[test]
fn a_removed_obstacle_gives_its_place_back() {
    let mut world = carved_floor();

    update_nav_mesh_obstacles_2d(&[], &mut world);

    assert!(walkable(&world, AGENT, FIRST));
    assert_eq!(world.nav_mesh_generation(AGENT), 3);
}

#[test]
fn an_obstacle_swapped_for_another_moves_the_carve() {
    let mut world = carved_floor();

    update_nav_mesh_obstacles_2d(&[observed(2, SECOND)], &mut world);

    assert!(walkable(&world, AGENT, FIRST));
    assert!(!walkable(&world, AGENT, SECOND));
}

#[test]
fn an_obstacle_moved_past_its_threshold_moves_the_carve_and_a_smaller_move_does_not() {
    let mut world = carved_floor();
    let threshold = NavMeshObstacle2D::default().carve_move_threshold();
    assert!(threshold > 0.0 && threshold < 1.0);

    update_nav_mesh_obstacles_2d(&[observed(1, FIRST + Vec2::X * threshold * 0.5)], &mut world);
    assert_eq!(world.nav_mesh_generation(AGENT), 2);
    assert!(world.carve_current.contains(&AGENT));

    update_nav_mesh_obstacles_2d(&[observed(1, SECOND)], &mut world);
    assert!(walkable(&world, AGENT, FIRST));
    assert!(!walkable(&world, AGENT, SECOND));
    assert_eq!(world.nav_mesh_generation(AGENT), 3);
}

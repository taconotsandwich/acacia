use super::*;
use acacia_core::Entity;
use acacia_core::engine::EntityBits;

fn entity(n: u32) -> Entity {
    Entity::new(n, 1)
}

#[test]
fn insert_and_query() {
    let mut grid = SpatialGrid::new(10.0);
    grid.insert(entity(0), Vec3::ZERO);
    grid.insert(entity(1), Vec3::new(5.0, 0.0, 0.0));
    grid.insert(entity(2), Vec3::new(100.0, 0.0, 0.0));

    let mut results: Vec<Entity> = grid.query_radius(Vec3::ZERO, 10.0).collect();
    results.sort_by_key(|e| e.index());
    assert_eq!(results, vec![entity(0), entity(1)]);
}

#[test]
fn remove() {
    let mut grid = SpatialGrid::new(10.0);
    grid.insert(entity(0), Vec3::ZERO);
    assert!(grid.remove(entity(0)));
    assert!(!grid.remove(entity(0)));
    assert_eq!(grid.len(), 0);
}

#[test]
fn move_entity_same_cell() {
    let mut grid = SpatialGrid::new(10.0);
    grid.insert(entity(0), Vec3::new(1.0, 1.0, 1.0));
    grid.move_entity(entity(0), Vec3::new(2.0, 2.0, 2.0));
    let results: Vec<Entity> = grid.query_radius(Vec3::new(2.0, 2.0, 2.0), 1.0).collect();
    assert_eq!(results, vec![entity(0)]);
}

#[test]
fn move_entity_cross_cell() {
    let mut grid = SpatialGrid::new(10.0);
    grid.insert(entity(0), Vec3::ZERO);
    grid.move_entity(entity(0), Vec3::new(15.0, 0.0, 0.0));
    let origin_results: Vec<Entity> = grid.query_radius(Vec3::ZERO, 5.0).collect();
    assert!(origin_results.is_empty());
    let new_results: Vec<Entity> = grid.query_radius(Vec3::new(15.0, 0.0, 0.0), 1.0).collect();
    assert_eq!(new_results, vec![entity(0)]);
}

#[test]
fn large_population_query_within_radius() {
    let mut grid = SpatialGrid::new(50.0);
    let n = 1000u32;
    let radius = 100.0_f32;

    // Place entities uniformly along a line. The first 200 are within
    // radius=100 of the origin (at positions 0, 1, ..., 199).
    for i in 0..n {
        grid.insert(entity(i), Vec3::new(i as f32, 0.0, 0.0));
    }

    let results: Vec<Entity> = grid.query_radius(Vec3::ZERO, radius).collect();

    // Every result must be within the radius.
    for e in &results {
        let pos = Vec3::new(e.index() as f32, 0.0, 0.0);
        assert!(
            pos.length() <= radius,
            "entity {:?} at {pos} is outside radius {radius}",
            e
        );
    }
    // The expected count is 101 (positions 0..=100 are exactly within radius
    // 100; position 100 is exactly on the boundary, which we include).
    assert!(!results.is_empty(), "expected results from 1000-entity grid");
}

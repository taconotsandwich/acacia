use super::*;
use crate::navmesh::NavMesh3D;
use acacia_navigation::area::NavMeshArea;

#[test]
fn apply_area_costs_propagates_to_loaded_queries() {
    let mut nav = NavigationWorld::new();
    nav.load_navmesh(0, NavMesh3D::new(0));
    let cfg = NavigationConfig {
        areas: vec![NavMeshArea {
            index: 5,
            name: "Road".to_string(),
            cost: 0.25,
        }],
        ..NavigationConfig::default()
    };
    nav.apply_area_costs(&cfg);
    let q = nav.get_query(0).expect("query for type 0");
    assert!((q.area_cost(5) - 0.25).abs() < 1e-6);
}

#[test]
fn newly_loaded_navmesh_inherits_configured_costs() {
    let mut nav = NavigationWorld::new();
    let cfg = NavigationConfig {
        areas: vec![NavMeshArea {
            index: 5,
            name: "Road".to_string(),
            cost: 0.25,
        }],
        ..NavigationConfig::default()
    };
    nav.apply_area_costs(&cfg);
    // Load happens AFTER apply: the new query should inherit.
    nav.load_navmesh(7, NavMesh3D::new(7));
    let q = nav.get_query(7).expect("query for type 7");
    assert!((q.area_cost(5) - 0.25).abs() < 1e-6);
}

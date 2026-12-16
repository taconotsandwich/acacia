use super::*;
use crate::nav_mesh::NavMesh3D;
use acacia_navigation::area::NavMeshArea;
use acacia_navigation::settings::NavigationSettings;

fn road_costs() -> NavAreaCosts {
    NavAreaCosts::from_config(&NavigationSettings {
        areas: vec![NavMeshArea {
            index: 5,
            name: "Road".to_string(),
            cost: 0.25,
        }],
        ..NavigationSettings::default()
    })
}

#[test]
fn sync_area_costs_propagates_to_loaded_queries() {
    let mut nav = NavigationWorld3D::new();
    nav.load_nav_mesh(0, NavMesh3D::new(0));
    nav.sync_area_costs(&road_costs());
    let q = nav.query(0).expect("query for type 0");
    assert!((q.area_cost(5) - 0.25).abs() < 1e-6);
}

#[test]
fn newly_loaded_nav_mesh_inherits_synced_costs() {
    let mut nav = NavigationWorld3D::new();
    nav.sync_area_costs(&road_costs());
    // Load happens AFTER the sync: the new query should inherit.
    nav.load_nav_mesh(7, NavMesh3D::new(7));
    let q = nav.query(7).expect("query for type 7");
    assert!((q.area_cost(5) - 0.25).abs() < 1e-6);
}

#[test]
fn synced_agent_costs_reach_only_that_agent_type() {
    let mut nav = NavigationWorld3D::new();
    nav.load_nav_mesh(0, NavMesh3D::new(0));
    nav.load_nav_mesh(1, NavMesh3D::new(1));
    let mut costs = NavAreaCosts::default();
    costs.set(1, 5, 4.0).expect("area 5 is in range");
    nav.sync_area_costs(&costs);
    assert!((nav.query(0).expect("type 0").area_cost(5) - 1.0).abs() < 1e-6);
    assert!((nav.query(1).expect("type 1").area_cost(5) - 4.0).abs() < 1e-6);
}

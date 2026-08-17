//! Startup system that pushes [`crate::config::NavigationConfig`] area-cost
//! overrides into the navigation world. Runs in `Phase::EarlyUpdate` under
//! the set name `"NavConfigInit"`. The system is idempotent: only the first
//! call (per app instance) actually applies the costs; subsequent ticks
//! are a no-op once the navigation world has marked the costs applied.

use acacia_ecs::system::param::{Res, ResMut};

use crate::config::NavigationConfig;
use crate::resources::NavigationWorld;

/// Push the project-level area costs from [`NavigationConfig`] into every
/// [`crate::query::NavMeshQuery3D`] managed by [`NavigationWorld`]. Idempotent:
/// the navigation world records the applied costs so re-running this system
/// (or re-loading a navmesh) keeps them in sync.
pub fn apply_config_area_costs_system(
    config: Res<NavigationConfig>,
    mut nav_world: ResMut<NavigationWorld>,
) {
    // Cheap when the area set is unchanged: `apply_area_costs` writes into
    // the per-query area cost table whose values are already what we'd
    // overwrite. The hashmap is small (project area count) so even running
    // this every tick is sub-microsecond.
    nav_world.apply_area_costs(&config);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::area::NavMeshArea;
    use crate::navmesh::NavMesh3D;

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
}

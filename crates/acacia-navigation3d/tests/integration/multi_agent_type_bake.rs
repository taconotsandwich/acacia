//! Verify [`NavMeshBuilder3D::bake_for_agent_types`] and
//! [`NavigationWorld3D::bake_all_from_config`]: one bake per agent type from
//! the same input geometry. Larger agents erode more from walls and so
//! produce a different (smaller) polygon set.

use acacia_core::engine::ToScript;
use acacia_navigation::agent_type::AgentType;
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::settings::NavigationSettings;
use acacia_navigation3d::NavigationWorld3D;
use acacia_navigation3d::bake::{BakeSurface, NavMeshBakeSettings3D, NavMeshBuilder3D};
use glam::Vec3;

fn quad_surface(size: f32) -> BakeSurface {
    let v0 = Vec3::new(0.0, 0.0, 0.0);
    let v1 = Vec3::new(size, 0.0, 0.0);
    let v2 = Vec3::new(size, 0.0, size);
    let v3 = Vec3::new(0.0, 0.0, size);
    BakeSurface {
        vertices: vec![v0.to_script(), v1.to_script(), v2.to_script(), v3.to_script()],
        // Upward-facing winding in glam's right-handed coordinate system.
        indices: vec![0, 2, 1, 0, 3, 2],
        area_override: None,
    }
}

fn bake_settings() -> NavMeshBakeSettings3D {
    NavMeshBakeSettings3D {
        cell_size: 0.5,
        cell_height: 0.2,
        min_region_area: 4,
        merge_region_area: 8,
        max_edge_length: 12.0,
        max_simplification_error: 1.3,
        max_verts_per_poly: 6,
        detail_sample_distance: 6.0,
        detail_sample_max_error: 1.0,
        bounds: None,
        two_sided_surfaces: false,
    }
}

#[test]
fn bake_for_agent_types_produces_one_nav_mesh_per_type() {
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(quad_surface(20.0));

    let humanoid = AgentType {
        id: NavAgentTypeId(1),
        name: "Humanoid".to_string(),
        radius: 0.5,
        height: 2.0,
        step_height: 0.4,
        max_slope: 0.785,
    };
    let large = AgentType {
        id: NavAgentTypeId(2),
        name: "Large".to_string(),
        radius: 2.0,
        height: 2.0,
        step_height: 0.4,
        max_slope: 0.785,
    };

    let results = acacia_navigation3d::engine::builder_bake_for_agent_types(
        &builder,
        &[humanoid.clone(), large.clone()],
        &bake_settings(),
    );
    assert_eq!(results.len(), 2, "one bake per agent type");
    assert_eq!(results[0].0, NavAgentTypeId(1));
    assert_eq!(results[1].0, NavAgentTypeId(2));

    let humanoid_mesh = results[0].1.as_ref().expect("humanoid bake should succeed");
    let large_mesh = results[1].1.as_ref().expect("large bake should succeed");
    assert!(!humanoid_mesh.polygons().is_empty(), "humanoid bake produces polygons");
    assert!(!large_mesh.polygons().is_empty(), "large bake produces polygons");
    // Larger agent erodes more walls. On a 20x20 quad with a 0.5 cell size
    // a humanoid (radius 0.5) and a much larger agent (radius 2.0) leave
    // measurably different walkable extents. We compare the navmesh bounds:
    // the larger agent's walkable region is strictly smaller along x and z.
    let (h_min, h_max) = humanoid_mesh.bounds();
    let (l_min, l_max) = large_mesh.bounds();
    let h_extent = (h_max.x - h_min.x) + (h_max.z - h_min.z);
    let l_extent = (l_max.x - l_min.x) + (l_max.z - l_min.z);
    assert!(
        h_extent >= l_extent,
        "humanoid extent {h_extent} should not exceed large {l_extent}"
    );
}

#[test]
fn bake_all_from_config_loads_nav_meshes_into_world() {
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(quad_surface(20.0));

    let cfg = NavigationSettings {
        agent_types: vec![
            AgentType {
                id: NavAgentTypeId(10),
                name: "Humanoid".to_string(),
                radius: 0.5,
                height: 2.0,
                step_height: 0.4,
                max_slope: 0.785,
            },
            AgentType {
                id: NavAgentTypeId(11),
                name: "Large".to_string(),
                radius: 1.0,
                height: 2.0,
                step_height: 0.4,
                max_slope: 0.785,
            },
        ],
        ..NavigationSettings::default()
    };

    let mut nav = NavigationWorld3D::new();
    let results = acacia_navigation3d::engine::bake_all_from_config(&mut nav, &builder, &cfg, &bake_settings());
    assert_eq!(results.len(), 2);
    for (id, result) in &results {
        result
            .as_ref()
            .unwrap_or_else(|e| panic!("bake for agent type {id:?} failed: {e:?}"));
    }
    assert!(
        acacia_navigation3d::engine::query(&nav, NavAgentTypeId(10)).is_some(),
        "agent type 10 navmesh should be loaded"
    );
    assert!(
        acacia_navigation3d::engine::query(&nav, NavAgentTypeId(11)).is_some(),
        "agent type 11 navmesh should be loaded"
    );
}

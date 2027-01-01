//! Adversarial unit tests. Feed the public navigation API with NaN, infinity,
//! zero-volume bounds, degenerate triangles, backward-facing winding,
//! oversized obstacles, malformed area-modifier coverage, and other inputs a
//! shipping game might still accidentally hand the runtime. The system must
//! degrade gracefully (return an error, an empty result, or a sentinel
//! velocity) and never panic.
//!
//! Hardening pass: this file documents the contract on bad
//! inputs. If a behavioral change requires touching the public API surface,
//! flag the test `#[ignore]` with the rationale and write up the deferral.

use acacia_core::{Entity, Vector3};
use std::sync::Arc;

use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::AREA_WALKABLE;
use acacia_navigation::settings::NavigationSettings;
use acacia_navigation::{
    agent_type::AgentType,
    area::NavMeshArea,
    rvo::{RvoAgentParams, RvoSimulation},
};
use acacia_navigation3d::bake::AreaModifierShape;
use acacia_navigation3d::bake::{BakeError3D, BakeObstacle, BakeSurface, NavMeshBakeSettings3D};
use acacia_navigation3d::components::NavMeshAreaModifier;
use acacia_navigation3d::nav_mesh::{NavMesh3D, NavMeshPolygon3D};
use acacia_navigation3d::obstacle::ObstacleShape3D;
use acacia_navigation3d::off_mesh_link::OffMeshLink;
use acacia_navigation3d::query::NavMeshQuery3D;
use acacia_navigation3d::{BakeAreaModifier, NavBvh, NavMeshBuilder3D, NavigationWorld3D, ObstacleVolume};
use glam::{Vec2, Vec3};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Build a tiny CCW flat-quad navmesh on Y=0 spanning [0,4] x [0,4] with a
/// single 4-vertex polygon. Hand-authored so we have something to query
/// against without going through bake.
fn single_quad_nav_mesh() -> NavMesh3D {
    let vertices = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(4.0, 0.0, 0.0),
        Vec3::new(4.0, 0.0, 4.0),
        Vec3::new(0.0, 0.0, 4.0),
    ];
    let mut vertex_indices = [NavMeshPolygon3D::SENTINEL; 6];
    vertex_indices[0] = 0;
    vertex_indices[1] = 1;
    vertex_indices[2] = 2;
    vertex_indices[3] = 3;
    let polys = vec![NavMeshPolygon3D {
        vertex_indices,
        neighbors: [NavMeshPolygon3D::SENTINEL; 6],
        vertex_count: 4,
        area: AREA_WALKABLE,
    }];
    let area_ids = vec![AREA_WALKABLE];
    let bvh = NavBvh::build(&polys, &vertices);
    let mut mesh = NavMesh3D::new(NavAgentTypeId(0));
    mesh.set_for_test(vertices, polys, area_ids, bvh);
    mesh
}

fn loaded_world() -> NavigationWorld3D {
    let mut world = NavigationWorld3D::new();
    acacia_navigation3d::engine::load_nav_mesh(&mut world, NavAgentTypeId(0), single_quad_nav_mesh());
    world
}

fn flat_quad_surface() -> BakeSurface {
    BakeSurface {
        vertices: vec![
            Vector3::new(-2.0, 0.0, -2.0),
            Vector3::new(2.0, 0.0, -2.0),
            Vector3::new(2.0, 0.0, 2.0),
            Vector3::new(-2.0, 0.0, 2.0),
        ],
        // Upward-facing winding in glam's right-handed system: cross product
        // of (v2-v0) x (v1-v0) yields +Y, marking the quad walkable under
        // the default one-sided slope filter.
        indices: vec![0, 2, 1, 0, 3, 2],
        area_override: None,
    }
}

// ---------------------------------------------------------------------------
// find_path / sample_position / raycast / is_reachable adversarial inputs
// ---------------------------------------------------------------------------

mod query;

mod bake;

mod systems;

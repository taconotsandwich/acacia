//! Adversarial unit tests. Feed the public navigation API with NaN, infinity,
//! zero-volume bounds, degenerate triangles, backward-facing winding,
//! oversized obstacles, malformed area-modifier coverage, and other inputs a
//! shipping game might still accidentally hand the runtime. The system must
//! degrade gracefully (return an error, an empty result, or a sentinel
//! velocity) and never panic.
//!
//! Hardening pass per spec §13: this file documents the contract on bad
//! inputs. If a behavioral change requires touching the public API surface,
//! flag the test `#[ignore]` with the rationale and write up the deferral.

use std::sync::Arc;

use acacia_core::Entity;
use acacia_navigation::area::AREA_WALKABLE;
use acacia_navigation::area_costs::NavAreaCosts;
use acacia_navigation::config::NavigationConfig;
use acacia_navigation::{
    agent_type::AgentType,
    area::NavMeshArea,
    rvo::{RvoAgentParams, RvoSimulation},
};
use acacia_navigation_core::bake::AreaModifierShape;
use acacia_navigation_core::bake::{BakeError, BakeObstacle, BakeSurface, NavMeshBakeSettings};
use acacia_navigation_core::navmesh::{NavMesh3D, NavMeshPolygon};
use acacia_navigation_core::obstacle::ObstacleShape3D;
use acacia_navigation_core::off_mesh_link::OffMeshLink;
use acacia_navigation_core::query::NavMeshQuery3D;
use acacia_navigation_core::{
    BakeAreaModifier, NavBvh, NavMeshBuilder3D, NavigationWorld, ObstacleVolume,
};
use acacia_navigation3d::components::NavMeshAreaModifier;
use glam::{Quat, Vec2, Vec3};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Build a tiny CCW flat-quad navmesh on Y=0 spanning [0,4] x [0,4] with a
/// single 4-vertex polygon. Hand-authored so we have something to query
/// against without going through bake.
fn single_quad_navmesh() -> NavMesh3D {
    let vertices = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(4.0, 0.0, 0.0),
        Vec3::new(4.0, 0.0, 4.0),
        Vec3::new(0.0, 0.0, 4.0),
    ];
    let mut vertex_indices = [NavMeshPolygon::SENTINEL; 6];
    vertex_indices[0] = 0;
    vertex_indices[1] = 1;
    vertex_indices[2] = 2;
    vertex_indices[3] = 3;
    let polys = vec![NavMeshPolygon {
        vertex_indices,
        neighbors: [NavMeshPolygon::SENTINEL; 6],
        vertex_count: 4,
        area: AREA_WALKABLE,
    }];
    let area_ids = vec![AREA_WALKABLE];
    let bvh = NavBvh::build(&polys, &vertices);
    let mut mesh = NavMesh3D::new(0);
    mesh.set_for_test(vertices, polys, area_ids, bvh);
    mesh
}

fn loaded_world() -> NavigationWorld {
    let mut world = NavigationWorld::new();
    world.load_navmesh(0, single_quad_navmesh());
    world
}

fn flat_quad_surface() -> BakeSurface {
    BakeSurface {
        vertices: vec![
            Vec3::new(-2.0, 0.0, -2.0),
            Vec3::new(2.0, 0.0, -2.0),
            Vec3::new(2.0, 0.0, 2.0),
            Vec3::new(-2.0, 0.0, 2.0),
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

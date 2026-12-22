use acacia_ecs::{Res, ResMut, Resource};
use acacia_gizmos::{GizmoConfigStore, GizmoPrimitiveBatch, Gizmos3D};
use acacia_navigation3d::{NavBvh, NavMesh3D, NavMeshPolygon3D};
use glam::Vec3;

use super::*;

#[derive(Default)]
pub struct CapturedNavigationQueue {
    pub lines: usize,
    pub triangles: usize,
}

impl Resource for CapturedNavigationQueue {}

pub fn capture_navigation_queue(gizmos: Res<Gizmos3D>, mut captured: ResMut<CapturedNavigationQueue>) {
    let mut batch = GizmoPrimitiveBatch::default();
    acacia_gizmos::engine::collect_gizmos_3d(&gizmos, &GizmoConfigStore::new(), &mut batch);
    captured.lines = batch.segments.len();
    captured.triangles = batch.triangles.len();
}

pub fn square_nav_mesh() -> NavMesh3D {
    let vertices = vec![
        Vec3::new(-0.75, 0.0, -0.75),
        Vec3::new(0.75, 0.0, -0.75),
        Vec3::new(0.75, 0.0, 0.75),
        Vec3::new(-0.75, 0.0, 0.75),
    ];
    let mut indices = [NavMeshPolygon3D::SENTINEL; 6];
    indices[..4].copy_from_slice(&[0, 1, 2, 3]);
    let polygons = vec![NavMeshPolygon3D {
        vertex_indices: indices,
        neighbors: [NavMeshPolygon3D::SENTINEL; 6],
        vertex_count: 4,
        area: 0,
    }];
    let bvh = NavBvh::build(&polygons, &vertices);
    let mut mesh = NavMesh3D::new(Default::default());
    mesh.set_for_test(vertices, polygons, vec![0], bvh);
    mesh
}

pub fn render_ready(renderer: &mut ViewportRenderer) -> Vec<u8> {
    let fallback = renderer.render();
    renderer
        .wait_for_pending_readback(acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT)
        .unwrap_or(fallback)
}

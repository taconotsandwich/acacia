//! Rays over the loaded tiles of a tiled navmesh.

use std::sync::Arc;

use acacia_core::Vector3;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_navigation::raycast::NavRaycastReason;
use glam::Vec3;
use hashbrown::HashSet;

use crate::nav_mesh::NavMeshPolygon3D;
use crate::query::{NavRaycastHit3D, default_extents, polygon_ray_exit};

use super::format::{NavMeshTile, PORTAL_EDGE_EPS};
use super::mesh::{PortalTargets, TiledNavMesh};
use super::query::{TiledNavMeshQuery, TiledPoly};

impl TiledNavMeshQuery {
    /// Trace a ray along the surface of the loaded tiles and stop at the first
    /// edge that leads nowhere, an edge toward a tile that is not loaded
    /// included. `None` means the whole segment is walkable. Area costs do not
    /// stop the ray.
    pub fn raycast(&self, start: Vector3, end: Vector3) -> Option<NavRaycastHit3D> {
        let Some(nearest) = self.find_nearest_poly(start, default_extents().to_script()) else {
            return Some(NavRaycastHit3D::at_start(start, NavRaycastReason::StartOffMesh));
        };
        let (start, end) = (start.to_glam(), end.to_glam());
        let mut current = nearest.poly;
        let mut position = nearest.position.to_glam();

        // Each polygon is crossed once, which ends a loop over bad adjacency.
        let mut visited: HashSet<TiledPoly> = HashSet::new();
        while visited.insert(current) {
            let Some((tile, targets)) = self.tiled().tile_with_portal_targets(current.tile) else {
                break;
            };
            let Some(polygon) = tile.mesh.polygons().get(current.poly as usize) else {
                break;
            };
            let exit = polygon_ray_exit(polygon, tile.mesh.vertices(), position, end)?;
            position = exit.point;
            let next = if exit.neighbor == NavMeshPolygon3D::SENTINEL {
                portal_target(self.tiled(), &tile, &targets, current.poly, exit.point)
            } else {
                Some(TiledPoly {
                    tile: current.tile,
                    poly: exit.neighbor,
                })
            };
            match next {
                Some(next) if !visited.contains(&next) => current = next,
                _ => return Some(NavRaycastHit3D::at_edge(start, exit.point, exit.normal)),
            }
        }
        Some(NavRaycastHit3D::at_edge(start, position, Vec3::ZERO))
    }
}

/// The polygon across the portal of `from_poly` that `point` lies on, when its
/// tile is loaded.
fn portal_target(
    tiled: &Arc<TiledNavMesh>,
    tile: &NavMeshTile,
    targets: &PortalTargets,
    from_poly: u32,
    point: Vec3,
) -> Option<TiledPoly> {
    tile.portals
        .iter()
        .zip(targets.iter())
        .filter(|(portal, _)| portal.from_poly == from_poly && on_edge_xz(portal.edge_a, portal.edge_b, point))
        .find_map(|(portal, target)| {
            let poly = (*target)?;
            tiled.is_loaded(portal.to_tile).then_some(TiledPoly {
                tile: portal.to_tile,
                poly,
            })
        })
}

/// Whether `point` lies on the segment `a` to `b` over the XZ plane, as near as
/// two tiles' copies of one edge have to agree.
fn on_edge_xz(a: Vec3, b: Vec3, point: Vec3) -> bool {
    let flat = |v: Vec3| v.with_y(0.0);
    let (a, edge, offset) = (flat(a), flat(b) - flat(a), flat(point) - flat(a));
    let along = if edge.length_squared() > 0.0 {
        (offset.dot(edge) / edge.length_squared()).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (a + edge * along).distance(flat(point)) <= PORTAL_EDGE_EPS
}

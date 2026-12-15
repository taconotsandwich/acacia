use glam::Vec3;
use hashbrown::{HashMap, HashSet};

use crate::bvh::NavBvh;
use crate::nav_mesh::{NavMesh3D, NavMeshPolygon3D};
use crate::off_mesh_link::OffMeshLink;
use crate::pathfind::astar::polygon_centroid;

use super::TileCoord;
use super::format::{NavMeshTile, TilePortal};

// =========================================================================
// from_navmesh splitter + portal extraction
// =========================================================================

/// Partition `source` into a single tile at `coord`. Polygons whose centroid
/// lies inside the tile's XZ rectangle are kept; polygons that cross the tile
/// boundary are kept on whichever side their centroid sits, with the
/// boundary edge classified as a portal.
pub(super) fn partition_nav_mesh_into_tile(
    source: &NavMesh3D,
    coord: TileCoord,
    tile_size: f32,
    tile_aabb: (Vec3, Vec3),
) -> NavMeshTile {
    let polygons = source.polygons();
    let vertices = source.vertices();
    if polygons.is_empty() {
        return NavMeshTile {
            mesh: NavMesh3D::new(source.agent_type_id()),
            coord,
            tile_aabb,
            portals: Vec::new(),
        };
    }

    let (min, max) = tile_aabb;
    let xz_min = (min.x, min.z);
    let xz_max = (max.x, max.z);

    // First pass: pick polygons whose centroid lies inside this tile.
    let mut keep: Vec<u32> = Vec::new();
    for idx in 0..polygons.len() {
        let centroid = polygon_centroid(source, idx as u32);
        if inside_xz(centroid, xz_min, xz_max) {
            keep.push(idx as u32);
        }
    }

    // Map old-poly-index -> new-poly-index for the rebuilt tile mesh, plus
    // an old-vertex-index -> new-vertex-index table (densely packed).
    let mut new_poly_of_old: HashMap<u32, u32> = HashMap::new();
    let mut new_vertex_of_old: HashMap<u32, u32> = HashMap::new();
    let mut new_vertices: Vec<Vec3> = Vec::new();
    let mut new_polygons: Vec<NavMeshPolygon3D> = Vec::with_capacity(keep.len());
    let mut new_area_ids: Vec<u8> = Vec::with_capacity(keep.len());

    for (new_idx, &old_idx) in keep.iter().enumerate() {
        let poly = &polygons[old_idx as usize];
        let mut new_poly = NavMeshPolygon3D {
            vertex_count: poly.vertex_count,
            area: poly.area,
            ..NavMeshPolygon3D::default()
        };
        let take = poly.vertex_count.min(6) as usize;
        for slot in 0..take {
            let old_v = poly.vertex_indices[slot];
            if old_v == NavMeshPolygon3D::SENTINEL {
                new_poly.vertex_indices[slot] = NavMeshPolygon3D::SENTINEL;
                continue;
            }
            let new_v = match new_vertex_of_old.get(&old_v) {
                Some(&v) => v,
                None => {
                    let v = new_vertices.len() as u32;
                    new_vertices.push(vertices.get(old_v as usize).copied().unwrap_or(Vec3::ZERO));
                    new_vertex_of_old.insert(old_v, v);
                    v
                }
            };
            new_poly.vertex_indices[slot] = new_v;
        }
        new_polygons.push(new_poly);
        new_area_ids.push(poly.area);
        new_poly_of_old.insert(old_idx, new_idx as u32);
    }

    // Second pass: rewrite neighbors, and emit a portal record for each
    // neighbor that fell outside the tile.
    let mut portals: Vec<TilePortal> = Vec::new();
    let kept_set: HashSet<u32> = keep.iter().copied().collect();
    for &old_idx in &keep {
        let poly = &polygons[old_idx as usize];
        let new_idx = new_poly_of_old[&old_idx];
        let take = poly.vertex_count.min(6) as usize;
        for slot in 0..take {
            let neighbor = poly.neighbors[slot];
            if neighbor == NavMeshPolygon3D::SENTINEL {
                continue;
            }
            if kept_set.contains(&neighbor) {
                // Same-tile neighbor: rewrite to the new index.
                new_polygons[new_idx as usize].neighbors[slot] = new_poly_of_old[&neighbor];
                continue;
            }
            // Cross-tile neighbor: emit a portal record. Resolve the
            // destination tile from the neighbor's centroid.
            let nb_centroid = polygon_centroid(source, neighbor);
            let to_tile = TileCoord::from_world(nb_centroid.x, nb_centroid.z, tile_size);
            // Identify the shared edge: it's the edge at this slot in the
            // owning polygon (vertex `slot` to `slot+1`).
            let v0 = poly.vertex_indices[slot];
            let v1 = poly.vertex_indices[(slot + 1) % take];
            let p0 = vertices.get(v0 as usize).copied().unwrap_or(Vec3::ZERO);
            let p1 = vertices.get(v1 as usize).copied().unwrap_or(Vec3::ZERO);
            portals.push(TilePortal {
                from_poly: new_idx,
                to_tile,
                edge_a: p0,
                edge_b: p1,
            });
            // Leave the neighbor slot empty (SENTINEL) so in-tile A* never
            // walks into a missing polygon. Portals are stored separately.
            new_polygons[new_idx as usize].neighbors[slot] = NavMeshPolygon3D::SENTINEL;
        }
    }

    // Build the per-tile BVH and assemble a fresh NavMesh3D.
    let bvh = NavBvh::build(&new_polygons, &new_vertices);
    let mesh = NavMesh3D::from_baked(
        source.agent_type_id(),
        new_vertices,
        new_polygons,
        new_area_ids,
        Vec::new(),                // detail vertices not split per-tile in v1
        Vec::new(),                // detail triangles not split per-tile in v1
        Vec::<OffMeshLink>::new(), // off-mesh links not split per-tile in v1
        bvh,
        tile_aabb,
    );

    NavMeshTile {
        mesh,
        coord,
        tile_aabb,
        portals,
    }
}

fn inside_xz(p: Vec3, xz_min: (f32, f32), xz_max: (f32, f32)) -> bool {
    p.x >= xz_min.0 && p.x < xz_max.0 && p.z >= xz_min.1 && p.z < xz_max.1
}

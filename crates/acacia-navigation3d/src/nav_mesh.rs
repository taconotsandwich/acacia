//! Baked navmesh data: vertices, polygons, detail mesh, off-mesh links, and
//! the BVH spatial index. Immutable after construction. The runtime shares it
//! via [`std::sync::Arc`] for thread-safe queries.

use std::ops::Range;

use acacia_navigation::agent_type::NavAgentTypeId;
use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::bvh::NavBvh;
use crate::off_mesh_link::OffMeshLink;

/// A single convex polygon (3-6 vertices) on the navmesh, plus adjacency to
/// its neighbors. Unused slots in `vertex_indices` / `neighbors` are set to
/// [`Self::SENTINEL`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NavMeshPolygon3D {
    /// Vertex indices (up to `max_verts_per_poly`, unused slots set to `u32::MAX`).
    pub vertex_indices: [u32; 6],
    /// Neighbor polygon indices per edge (`u32::MAX` = border edge).
    pub neighbors: [u32; 6],
    /// Number of active vertices in this polygon (3-6).
    pub vertex_count: u8,
    /// Area type index.
    pub area: u8,
}

impl NavMeshPolygon3D {
    /// Sentinel marking an unused vertex / neighbor slot.
    pub const SENTINEL: u32 = u32::MAX;
}

impl Default for NavMeshPolygon3D {
    fn default() -> Self {
        Self {
            vertex_indices: [Self::SENTINEL; 6],
            neighbors: [Self::SENTINEL; 6],
            vertex_count: 0,
            area: 0,
        }
    }
}

/// Identifier for a hierarchical pathfinding cluster. Clusters are dense and
/// 0-indexed. `NavMeshPolygon3D::CLUSTER_NONE` (`u16::MAX`) marks polygons that
/// were not assigned a cluster (rare; the bake pass assigns every reachable
/// polygon).
pub type ClusterId = u16;

/// A directed portal between two adjacent clusters. Each shared polygon edge
/// produces a pair of portals (one in each direction). Hierarchical A* uses
/// these portals as the abstract graph nodes when paths cross cluster
/// boundaries.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClusterPortal {
    /// Cluster on the originating side of the portal.
    pub from_cluster: ClusterId,
    /// Cluster on the destination side of the portal.
    pub to_cluster: ClusterId,
    /// Polygon in `from_cluster` adjacent to the portal.
    pub from_polygon: u32,
    /// Polygon in `to_cluster` adjacent to the portal.
    pub to_polygon: u32,
    /// World-space midpoint of the shared edge. Used as the portal's anchor
    /// for the abstract A* heuristic and as the funnel handoff point.
    pub midpoint: Vec3,
}

impl ClusterPortal {
    /// Sentinel marking a missing cluster id.
    pub const CLUSTER_NONE: ClusterId = u16::MAX;
}

/// The baked navmesh. Immutable after construction; shared via [`std::sync::Arc`]
/// for thread-safe queries.
///
/// Fields are `pub(crate)` so internal modules (baking, queries) can construct
/// and read them, but external code goes through accessor methods.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct NavMesh3D {
    pub(crate) vertices: Vec<Vec3>,
    pub(crate) polygons: Vec<NavMeshPolygon3D>,
    pub(crate) detail_vertices: Vec<Vec3>,
    pub(crate) detail_triangles: Vec<[u8; 4]>,
    pub(crate) off_mesh_links: Vec<OffMeshLink>,
    pub(crate) area_ids: Vec<u8>,
    pub(crate) bvh: NavBvh,
    pub(crate) agent_type_id: NavAgentTypeId,
    pub(crate) bounds: (Vec3, Vec3),
    /// Cluster id per polygon (parallel to `polygons`). `ClusterPortal::CLUSTER_NONE`
    /// means the polygon was not assigned a cluster (only possible if the
    /// clustering pass was skipped, e.g. on hand-authored test meshes).
    pub(crate) cluster_ids: Vec<ClusterId>,
    /// Portal records sorted by `from_cluster`. Lookup uses [`Self::cluster_portal_offsets`]
    /// to find the range belonging to a cluster.
    pub(crate) cluster_portals: Vec<ClusterPortal>,
    /// CSR offsets into `cluster_portals`: portals for cluster `c` live in
    /// `cluster_portals[cluster_portal_offsets[c]..cluster_portal_offsets[c+1]]`.
    /// Length is `cluster_count + 1`.
    pub(crate) cluster_portal_offsets: Vec<u32>,
    /// Number of distinct clusters. Polygons are tagged with ids in `0..cluster_count`
    /// (or `CLUSTER_NONE`).
    pub(crate) cluster_count: u32,
}

impl NavMesh3D {
    /// Construct an empty navmesh for the given agent type. Used as the
    /// starting point for the baking pipeline and as the default value
    /// returned by load failures.
    pub fn new(agent_type_id: NavAgentTypeId) -> Self {
        Self {
            vertices: Vec::new(),
            polygons: Vec::new(),
            detail_vertices: Vec::new(),
            detail_triangles: Vec::new(),
            off_mesh_links: Vec::new(),
            area_ids: Vec::new(),
            bvh: NavBvh::new(),
            agent_type_id,
            bounds: (Vec3::ZERO, Vec3::ZERO),
            cluster_ids: Vec::new(),
            cluster_portals: Vec::new(),
            cluster_portal_offsets: vec![0],
            cluster_count: 0,
        }
    }

    /// Polygon mesh vertices.
    pub fn vertices(&self) -> &[Vec3] {
        &self.vertices
    }

    /// Polygons, each with adjacency information.
    pub fn polygons(&self) -> &[NavMeshPolygon3D] {
        &self.polygons
    }

    /// Detail mesh vertices (height samples).
    pub fn detail_vertices(&self) -> &[Vec3] {
        &self.detail_vertices
    }

    /// Detail mesh triangles, encoded as `[u8; 4]` indices into the detail
    /// vertex array (4th byte reserved).
    pub fn detail_triangles(&self) -> &[[u8; 4]] {
        &self.detail_triangles
    }

    /// Off-mesh links baked into this navmesh.
    pub fn off_mesh_links(&self) -> &[OffMeshLink] {
        &self.off_mesh_links
    }

    /// Per-polygon area indices (parallel to [`Self::polygons`]).
    pub fn area_ids(&self) -> &[u8] {
        &self.area_ids
    }

    /// Bounding volume hierarchy for spatial queries.
    pub fn bvh(&self) -> &NavBvh {
        &self.bvh
    }

    /// Agent type identifier this navmesh was baked for.
    pub fn agent_type_id(&self) -> NavAgentTypeId {
        self.agent_type_id
    }

    /// Axis-aligned bounds of the navmesh (`min`, `max`).
    pub fn bounds(&self) -> (Vec3, Vec3) {
        self.bounds
    }

    /// Cluster id per polygon (parallel to [`Self::polygons`]). Empty if this
    /// navmesh predates the hierarchical pathfinder bake pass.
    pub fn cluster_ids(&self) -> &[ClusterId] {
        &self.cluster_ids
    }

    /// All cluster portals on this navmesh, sorted by `from_cluster`.
    pub fn cluster_portals(&self) -> &[ClusterPortal] {
        &self.cluster_portals
    }

    /// Number of distinct clusters in this navmesh.
    pub fn cluster_count(&self) -> u32 {
        self.cluster_count
    }

    /// Cluster id of the polygon at `poly_index`. Returns
    /// `ClusterPortal::CLUSTER_NONE` for unassigned polygons or out-of-bounds
    /// indices.
    pub fn polygon_cluster(&self, poly_index: u32) -> ClusterId {
        self.cluster_ids
            .get(poly_index as usize)
            .copied()
            .unwrap_or(ClusterPortal::CLUSTER_NONE)
    }

    /// Slice of portals whose `from_cluster` matches `cluster`. Empty when the
    /// cluster has no outgoing portals or the navmesh has no cluster index.
    pub fn portals_from(&self, cluster: ClusterId) -> &[ClusterPortal] {
        &self.cluster_portals[self.portal_indices_from(cluster)]
    }

    /// Indices into [`Self::cluster_portals`] of the portals whose
    /// `from_cluster` matches `cluster`, the range [`Self::portals_from`]
    /// slices. Empty when the cluster has no outgoing portals or the navmesh
    /// has no cluster index.
    pub fn portal_indices_from(&self, cluster: ClusterId) -> Range<usize> {
        let idx = cluster as usize;
        if idx + 1 >= self.cluster_portal_offsets.len() {
            return 0..0;
        }
        let start = self.cluster_portal_offsets[idx] as usize;
        let end = self.cluster_portal_offsets[idx + 1] as usize;
        if end > self.cluster_portals.len() || start > end {
            return 0..0;
        }
        start..end
    }

    /// Replace the mesh's geometry with hand-authored data and a freshly
    /// built spatial index. Intended for test and tooling code that wants to
    /// stand up a navmesh without going through the full Recast pipeline.
    /// Computes bounds from the supplied vertices.
    ///
    /// Hierarchical pathfinding metadata (cluster ids and portals) is rebuilt
    /// from the polygon adjacency graph so test meshes get the same
    /// fast-path behavior as baked meshes.
    pub fn set_for_test(
        &mut self,
        vertices: Vec<Vec3>,
        polygons: Vec<NavMeshPolygon3D>,
        area_ids: Vec<u8>,
        bvh: crate::bvh::NavBvh,
    ) {
        let (min, max) = compute_bounds(&vertices);
        self.bounds = (min, max);
        self.vertices = vertices;
        self.polygons = polygons;
        self.area_ids = area_ids;
        self.bvh = bvh;
        crate::cluster::rebuild_clusters_and_portals(self);
    }

    /// Append a hand-authored off-mesh link to this mesh. Intended for test
    /// code that wants to inject a link without rebaking. The baking
    /// pipeline writes links through [`Self::from_baked`].
    pub fn push_off_mesh_link(&mut self, link: OffMeshLink) {
        self.off_mesh_links.push(link);
    }

    /// Assemble a baked navmesh from its constituent buffers. Used by the
    /// baking pipeline to produce its final output. All buffers are taken by
    /// value; bounds are accepted as-is rather than recomputed so the caller
    /// can supply the bake bounds (which may exceed the polygon AABB by a
    /// padding margin).
    #[allow(clippy::too_many_arguments)]
    pub fn from_baked(
        agent_type_id: NavAgentTypeId,
        vertices: Vec<Vec3>,
        polygons: Vec<NavMeshPolygon3D>,
        area_ids: Vec<u8>,
        detail_vertices: Vec<Vec3>,
        detail_triangles: Vec<[u8; 4]>,
        off_mesh_links: Vec<crate::off_mesh_link::OffMeshLink>,
        bvh: crate::bvh::NavBvh,
        bounds: (Vec3, Vec3),
    ) -> Self {
        let mut mesh = Self {
            vertices,
            polygons,
            detail_vertices,
            detail_triangles,
            off_mesh_links,
            area_ids,
            bvh,
            agent_type_id,
            bounds,
            cluster_ids: Vec::new(),
            cluster_portals: Vec::new(),
            cluster_portal_offsets: vec![0],
            cluster_count: 0,
        };
        crate::cluster::rebuild_clusters_and_portals(&mut mesh);
        mesh
    }
}

fn compute_bounds(vertices: &[Vec3]) -> (Vec3, Vec3) {
    if vertices.is_empty() {
        return (Vec3::ZERO, Vec3::ZERO);
    }
    let mut min = vertices[0];
    let mut max = vertices[0];
    for v in &vertices[1..] {
        min = min.min(*v);
        max = max.max(*v);
    }
    (min, max)
}

/// Bake-time statistics for a loaded 3D navmesh. Returned by
/// [`crate::NavigationWorld3D::nav_mesh_stats`] for the editor's Navigation
/// window to display "X vertices, Y polygons, Z bytes".
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NavMeshStats3D {
    pub vertex_count: u32,
    pub polygon_count: u32,
    pub off_mesh_link_count: u32,
    /// Approximate in-memory size of the navmesh in bytes. Sums the size of
    /// each vector backing the mesh; does not include `Arc` overhead or
    /// the BVH internal allocation.
    pub estimated_bytes: u64,
    pub bounds_min: Vec3,
    pub bounds_max: Vec3,
}

#[cfg(test)]
#[path = "tests/nav_mesh/mod.rs"]
mod tests;

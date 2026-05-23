//! Baked navmesh data: vertices, polygons, detail mesh, off-mesh links, and
//! the BVH spatial index. Immutable after construction. The runtime shares it
//! via [`std::sync::Arc`] for thread-safe queries.

use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::bvh::NavBvh;
use crate::off_mesh_link::OffMeshLink;

/// A single convex polygon (3-6 vertices) on the navmesh, plus adjacency to
/// its neighbors. Unused slots in `vertex_indices` / `neighbors` are set to
/// [`Self::SENTINEL`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NavMeshPolygon {
    /// Vertex indices (up to `max_verts_per_poly`, unused slots set to `u32::MAX`).
    pub vertex_indices: [u32; 6],
    /// Neighbor polygon indices per edge (`u32::MAX` = border edge).
    pub neighbors: [u32; 6],
    /// Number of active vertices in this polygon (3-6).
    pub vertex_count: u8,
    /// Area type index.
    pub area: u8,
}

impl NavMeshPolygon {
    /// Sentinel marking an unused vertex / neighbor slot.
    pub const SENTINEL: u32 = u32::MAX;
}

impl Default for NavMeshPolygon {
    fn default() -> Self {
        Self {
            vertex_indices: [Self::SENTINEL; 6],
            neighbors: [Self::SENTINEL; 6],
            vertex_count: 0,
            area: 0,
        }
    }
}

/// The baked navmesh. Immutable after construction; shared via [`std::sync::Arc`]
/// for thread-safe queries.
///
/// Fields are `pub(crate)` so internal modules (baking, queries) can construct
/// and read them, but external code goes through accessor methods.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct NavMesh {
    pub(crate) vertices: Vec<Vec3>,
    pub(crate) polygons: Vec<NavMeshPolygon>,
    pub(crate) detail_vertices: Vec<Vec3>,
    pub(crate) detail_triangles: Vec<[u8; 4]>,
    pub(crate) off_mesh_links: Vec<OffMeshLink>,
    pub(crate) area_ids: Vec<u8>,
    pub(crate) bvh: NavBvh,
    pub(crate) agent_type_id: u32,
    pub(crate) bounds: (Vec3, Vec3),
}

impl NavMesh {
    /// Construct an empty navmesh for the given agent type. Used as the
    /// starting point for the baking pipeline and as the default value
    /// returned by load failures.
    pub fn new(agent_type_id: u32) -> Self {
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
        }
    }

    /// Polygon mesh vertices.
    pub fn vertices(&self) -> &[Vec3] {
        &self.vertices
    }

    /// Polygons, each with adjacency information.
    pub fn polygons(&self) -> &[NavMeshPolygon] {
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
    pub fn agent_type_id(&self) -> u32 {
        self.agent_type_id
    }

    /// Axis-aligned bounds of the navmesh (`min`, `max`).
    pub fn bounds(&self) -> (Vec3, Vec3) {
        self.bounds
    }

    /// Replace the mesh's geometry with hand-authored data and a freshly
    /// built spatial index. Intended for test and tooling code that wants to
    /// stand up a navmesh without going through the full Recast pipeline.
    /// Computes bounds from the supplied vertices.
    pub fn set_for_test(
        &mut self,
        vertices: Vec<Vec3>,
        polygons: Vec<NavMeshPolygon>,
        area_ids: Vec<u8>,
        bvh: crate::bvh::NavBvh,
    ) {
        let (min, max) = compute_bounds(&vertices);
        self.bounds = (min, max);
        self.vertices = vertices;
        self.polygons = polygons;
        self.area_ids = area_ids;
        self.bvh = bvh;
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
        agent_type_id: u32,
        vertices: Vec<Vec3>,
        polygons: Vec<NavMeshPolygon>,
        area_ids: Vec<u8>,
        detail_vertices: Vec<Vec3>,
        detail_triangles: Vec<[u8; 4]>,
        off_mesh_links: Vec<crate::off_mesh_link::OffMeshLink>,
        bvh: crate::bvh::NavBvh,
        bounds: (Vec3, Vec3),
    ) -> Self {
        Self {
            vertices,
            polygons,
            detail_vertices,
            detail_triangles,
            off_mesh_links,
            area_ids,
            bvh,
            agent_type_id,
            bounds,
        }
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

//! Binary ANAV navmesh asset format. The on-wire layout is documented in
//! spec section 4; we serialize the fields in the order listed there using
//! little-endian primitives.
//!
//! Format summary:
//!
//! ```text
//! Header:
//!   magic              [u8; 4]   = b"ANAV"
//!   version            u32       = 1
//!   agent_type_id      u32
//!   num_vertices       u32
//!   num_polygons       u32
//!   num_detail_verts   u32
//!   num_off_mesh_links u32
//!   bounds_min         [f32; 3]
//!   bounds_max         [f32; 3]
//!
//! Body:
//!   vertices           [f32; num_vertices * 3]
//!   polygons           [NavMeshPolygon; num_polygons]   (52 bytes each)
//!     vertex_indices   [u32; 6]                          (24)
//!     neighbors        [u32; 6]                          (24)
//!     vertex_count     u8                                 (1)
//!     area             u8                                 (1)
//!     padding          [u8; 2]                            (2)
//!   detail_vertices    [f32; num_detail_verts * 3]
//!   detail_tri_count   u32
//!   detail_triangles   [u8; detail_tri_count * 4]
//!   off_mesh_links     [OffMeshLinkRecord; num_off_mesh_links]
//!   area_ids_len       u32
//!   area_ids           [u8; area_ids_len]
//!   bvh_node_count     u32
//!   bvh_nodes          [BvhNodeRecord; bvh_node_count]   (28 bytes each)
//!
//! Cluster suffix:
//!   cluster_count      u32
//!   cluster_ids_len    u32
//!   cluster_ids        [u16; cluster_ids_len]
//!   cluster_portal_offsets_len u32
//!   cluster_portal_offsets     [u32; cluster_portal_offsets_len]
//!   cluster_portal_count       u32
//!   cluster_portals            [ClusterPortalRecord; cluster_portal_count]
//!     from_cluster     u16  (2)
//!     to_cluster       u16  (2)
//!     from_polygon     u32  (4)
//!     to_polygon       u32  (4)
//!     midpoint         [f32; 3]  (12)
//! ```

use glam::Vec3;
use thiserror::Error;

use crate::bvh::{NavBvh, NavBvhNode};
use crate::navmesh::{ClusterPortal, NavMesh3D, NavMeshPolygon};
use crate::off_mesh_link::OffMeshLink;

/// File magic identifying an ANAV blob.
pub const MAGIC: [u8; 4] = *b"ANAV";

/// The sole supported ANAV format version. It includes the complete cluster
/// index required by hierarchical pathfinding.
pub const NAVIGATION_MESH_V1: u32 = 1;

/// Size in bytes of the fixed header (magic + version + 5x u32 + 2x Vec3).
const HEADER_SIZE: usize = 4 + 4 + 4 + 4 + 4 + 4 + 4 + 12 + 12;

/// On-wire size of a single polygon record.
#[cfg(test)]
const POLYGON_SIZE: usize = 4 * 6 + 4 * 6 + 1 + 1 + 2;

/// On-wire size of a single off-mesh link record (without the tag payload).
/// start (12) + end (12) + bidirectional (1) + area (1) + width (4) + tag_len (4)
#[cfg(test)]
const OFF_MESH_LINK_FIXED_SIZE: usize = 12 + 12 + 1 + 1 + 4 + 4;

/// On-wire size of a single BVH node record.
#[cfg(test)]
const BVH_NODE_SIZE: usize = 12 + 12 + 4;

/// Errors produced when decoding an ANAV blob.
#[derive(Debug, Error, PartialEq)]
pub enum NavMeshDeserializeError {
    /// Magic bytes did not match `b"ANAV"`.
    #[error("invalid navmesh magic bytes")]
    BadMagic,
    /// Version field is not supported.
    #[error("unsupported navmesh version: {0}; expected v1")]
    UnsupportedVersion(u32),
    /// The blob is shorter than the fixed header.
    #[error("truncated navmesh header")]
    TruncatedHeader,
    /// The body could not be parsed (truncated, count mismatch, invalid utf-8).
    #[error("malformed navmesh body: {0}")]
    MalformedBody(String),
}

/// Serialize a [`NavMesh3D`] to its binary ANAV representation.
pub fn write_navmesh(navmesh: &NavMesh3D) -> Vec<u8> {
    let mut buf = Vec::new();
    write_header(&mut buf, navmesh);
    write_vertices(&mut buf, navmesh.vertices());
    write_polygons(&mut buf, navmesh.polygons());
    write_vertices(&mut buf, navmesh.detail_vertices());
    write_detail_triangles(&mut buf, navmesh.detail_triangles());
    write_off_mesh_links(&mut buf, navmesh.off_mesh_links());
    write_area_ids(&mut buf, navmesh.area_ids());
    write_bvh(&mut buf, navmesh.bvh());
    write_clusters(&mut buf, navmesh);
    buf
}

/// Deserialize a [`NavMesh3D`] from a binary ANAV blob.
pub fn read_navmesh(bytes: &[u8]) -> Result<NavMesh3D, NavMeshDeserializeError> {
    if bytes.len() < HEADER_SIZE {
        return Err(NavMeshDeserializeError::TruncatedHeader);
    }
    let mut cursor = Cursor::new(bytes);

    let magic = cursor.read_bytes(4)?;
    if magic != MAGIC {
        return Err(NavMeshDeserializeError::BadMagic);
    }
    let version = cursor.read_u32()?;
    if version != NAVIGATION_MESH_V1 {
        return Err(NavMeshDeserializeError::UnsupportedVersion(version));
    }
    let agent_type_id = cursor.read_u32()?;
    let num_vertices = cursor.read_u32()? as usize;
    let num_polygons = cursor.read_u32()? as usize;
    let num_detail_verts = cursor.read_u32()? as usize;
    let num_off_mesh_links = cursor.read_u32()? as usize;
    let bounds_min = cursor.read_vec3()?;
    let bounds_max = cursor.read_vec3()?;

    let mut vertices = Vec::with_capacity(num_vertices);
    for _ in 0..num_vertices {
        vertices.push(cursor.read_vec3()?);
    }

    let mut polygons = Vec::with_capacity(num_polygons);
    for _ in 0..num_polygons {
        polygons.push(read_polygon(&mut cursor)?);
    }

    let mut detail_vertices = Vec::with_capacity(num_detail_verts);
    for _ in 0..num_detail_verts {
        detail_vertices.push(cursor.read_vec3()?);
    }

    let detail_tri_count = cursor.read_u32()? as usize;
    let mut detail_triangles = Vec::with_capacity(detail_tri_count);
    for _ in 0..detail_tri_count {
        let mut tri = [0u8; 4];
        let raw = cursor.read_bytes(4)?;
        tri.copy_from_slice(raw);
        detail_triangles.push(tri);
    }

    let mut off_mesh_links = Vec::with_capacity(num_off_mesh_links);
    for _ in 0..num_off_mesh_links {
        off_mesh_links.push(read_off_mesh_link(&mut cursor)?);
    }

    let area_ids_len = cursor.read_u32()? as usize;
    let area_ids_slice = cursor.read_bytes(area_ids_len)?;
    let area_ids = area_ids_slice.to_vec();

    let bvh_count = cursor.read_u32()? as usize;
    let mut bvh_nodes = Vec::with_capacity(bvh_count);
    for _ in 0..bvh_count {
        bvh_nodes.push(read_bvh_node(&mut cursor)?);
    }
    let bvh = NavBvh { nodes: bvh_nodes };

    let (cluster_ids, cluster_portal_offsets, cluster_portals, cluster_count) =
        read_clusters(&mut cursor)?;

    cursor.finish()?;

    Ok(NavMesh3D {
        vertices,
        polygons,
        detail_vertices,
        detail_triangles,
        off_mesh_links,
        area_ids,
        bvh,
        agent_type_id,
        bounds: (bounds_min, bounds_max),
        cluster_ids,
        cluster_portals,
        cluster_portal_offsets,
        cluster_count,
    })
}

// ----- writers ----------------------------------------------------------

fn write_header(buf: &mut Vec<u8>, navmesh: &NavMesh3D) {
    buf.extend_from_slice(&MAGIC);
    buf.extend_from_slice(&NAVIGATION_MESH_V1.to_le_bytes());
    buf.extend_from_slice(&navmesh.agent_type_id().to_le_bytes());
    buf.extend_from_slice(&(navmesh.vertices().len() as u32).to_le_bytes());
    buf.extend_from_slice(&(navmesh.polygons().len() as u32).to_le_bytes());
    buf.extend_from_slice(&(navmesh.detail_vertices().len() as u32).to_le_bytes());
    buf.extend_from_slice(&(navmesh.off_mesh_links().len() as u32).to_le_bytes());
    let (bmin, bmax) = navmesh.bounds();
    write_vec3(buf, bmin);
    write_vec3(buf, bmax);
}

fn write_vertices(buf: &mut Vec<u8>, vertices: &[Vec3]) {
    for v in vertices {
        write_vec3(buf, *v);
    }
}

fn write_polygons(buf: &mut Vec<u8>, polygons: &[NavMeshPolygon]) {
    for poly in polygons {
        for v in poly.vertex_indices {
            buf.extend_from_slice(&v.to_le_bytes());
        }
        for n in poly.neighbors {
            buf.extend_from_slice(&n.to_le_bytes());
        }
        buf.push(poly.vertex_count);
        buf.push(poly.area);
        buf.extend_from_slice(&[0u8, 0u8]);
    }
}

fn write_detail_triangles(buf: &mut Vec<u8>, tris: &[[u8; 4]]) {
    buf.extend_from_slice(&(tris.len() as u32).to_le_bytes());
    for tri in tris {
        buf.extend_from_slice(tri);
    }
}

fn write_off_mesh_links(buf: &mut Vec<u8>, links: &[OffMeshLink]) {
    for link in links {
        write_vec3(buf, link.start);
        write_vec3(buf, link.end);
        buf.push(if link.bidirectional { 1 } else { 0 });
        buf.push(link.area);
        buf.extend_from_slice(&link.width.to_le_bytes());
        let tag_bytes = link.tag.as_bytes();
        buf.extend_from_slice(&(tag_bytes.len() as u32).to_le_bytes());
        buf.extend_from_slice(tag_bytes);
    }
}

fn write_area_ids(buf: &mut Vec<u8>, area_ids: &[u8]) {
    buf.extend_from_slice(&(area_ids.len() as u32).to_le_bytes());
    buf.extend_from_slice(area_ids);
}

fn write_bvh(buf: &mut Vec<u8>, bvh: &NavBvh) {
    buf.extend_from_slice(&(bvh.nodes.len() as u32).to_le_bytes());
    for node in &bvh.nodes {
        write_vec3(buf, node.aabb_min);
        write_vec3(buf, node.aabb_max);
        buf.extend_from_slice(&node.child_or_leaf.to_le_bytes());
    }
}

fn write_clusters(buf: &mut Vec<u8>, navmesh: &NavMesh3D) {
    buf.extend_from_slice(&navmesh.cluster_count.to_le_bytes());
    buf.extend_from_slice(&(navmesh.cluster_ids.len() as u32).to_le_bytes());
    for &c in &navmesh.cluster_ids {
        buf.extend_from_slice(&c.to_le_bytes());
    }
    buf.extend_from_slice(&(navmesh.cluster_portal_offsets.len() as u32).to_le_bytes());
    for &o in &navmesh.cluster_portal_offsets {
        buf.extend_from_slice(&o.to_le_bytes());
    }
    buf.extend_from_slice(&(navmesh.cluster_portals.len() as u32).to_le_bytes());
    for portal in &navmesh.cluster_portals {
        buf.extend_from_slice(&portal.from_cluster.to_le_bytes());
        buf.extend_from_slice(&portal.to_cluster.to_le_bytes());
        buf.extend_from_slice(&portal.from_polygon.to_le_bytes());
        buf.extend_from_slice(&portal.to_polygon.to_le_bytes());
        write_vec3(buf, portal.midpoint);
    }
}

fn write_vec3(buf: &mut Vec<u8>, v: Vec3) {
    buf.extend_from_slice(&v.x.to_le_bytes());
    buf.extend_from_slice(&v.y.to_le_bytes());
    buf.extend_from_slice(&v.z.to_le_bytes());
}

// ----- readers ----------------------------------------------------------

struct Cursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn read_bytes(&mut self, n: usize) -> Result<&'a [u8], NavMeshDeserializeError> {
        if self.pos + n > self.bytes.len() {
            return Err(NavMeshDeserializeError::MalformedBody(format!(
                "expected {} bytes at offset {}, only {} remain",
                n,
                self.pos,
                self.bytes.len() - self.pos
            )));
        }
        let slice = &self.bytes[self.pos..self.pos + n];
        self.pos += n;
        Ok(slice)
    }

    fn finish(&self) -> Result<(), NavMeshDeserializeError> {
        if self.pos != self.bytes.len() {
            return Err(NavMeshDeserializeError::MalformedBody(format!(
                "{} trailing bytes after navmesh body",
                self.bytes.len() - self.pos
            )));
        }
        Ok(())
    }

    fn read_u32(&mut self) -> Result<u32, NavMeshDeserializeError> {
        let bytes = self.read_bytes(4)?;
        Ok(u32::from_le_bytes(bytes.try_into().unwrap()))
    }

    fn read_u16(&mut self) -> Result<u16, NavMeshDeserializeError> {
        let bytes = self.read_bytes(2)?;
        Ok(u16::from_le_bytes(bytes.try_into().unwrap()))
    }

    fn read_i32(&mut self) -> Result<i32, NavMeshDeserializeError> {
        let bytes = self.read_bytes(4)?;
        Ok(i32::from_le_bytes(bytes.try_into().unwrap()))
    }

    fn read_f32(&mut self) -> Result<f32, NavMeshDeserializeError> {
        let bytes = self.read_bytes(4)?;
        Ok(f32::from_le_bytes(bytes.try_into().unwrap()))
    }

    fn read_vec3(&mut self) -> Result<Vec3, NavMeshDeserializeError> {
        let x = self.read_f32()?;
        let y = self.read_f32()?;
        let z = self.read_f32()?;
        Ok(Vec3::new(x, y, z))
    }
}

fn read_polygon(cursor: &mut Cursor<'_>) -> Result<NavMeshPolygon, NavMeshDeserializeError> {
    let mut vertex_indices = [0u32; 6];
    for slot in vertex_indices.iter_mut() {
        *slot = cursor.read_u32()?;
    }
    let mut neighbors = [0u32; 6];
    for slot in neighbors.iter_mut() {
        *slot = cursor.read_u32()?;
    }
    let header = cursor.read_bytes(4)?;
    let vertex_count = header[0];
    let area = header[1];
    Ok(NavMeshPolygon {
        vertex_indices,
        neighbors,
        vertex_count,
        area,
    })
}

fn read_off_mesh_link(cursor: &mut Cursor<'_>) -> Result<OffMeshLink, NavMeshDeserializeError> {
    let start = cursor.read_vec3()?;
    let end = cursor.read_vec3()?;
    let flags = cursor.read_bytes(2)?;
    let bidirectional = flags[0] != 0;
    let area = flags[1];
    let width = cursor.read_f32()?;
    let tag_len = cursor.read_u32()? as usize;
    let tag_bytes = cursor.read_bytes(tag_len)?;
    let tag = std::str::from_utf8(tag_bytes)
        .map_err(|e| NavMeshDeserializeError::MalformedBody(format!("invalid utf-8 tag: {e}")))?
        .to_string();
    Ok(OffMeshLink {
        start,
        end,
        bidirectional,
        area,
        width,
        tag,
    })
}

fn read_bvh_node(cursor: &mut Cursor<'_>) -> Result<NavBvhNode, NavMeshDeserializeError> {
    let aabb_min = cursor.read_vec3()?;
    let aabb_max = cursor.read_vec3()?;
    let child_or_leaf = cursor.read_i32()?;
    Ok(NavBvhNode {
        aabb_min,
        aabb_max,
        child_or_leaf,
    })
}

#[allow(clippy::type_complexity)]
fn read_clusters(
    cursor: &mut Cursor<'_>,
) -> Result<(Vec<u16>, Vec<u32>, Vec<ClusterPortal>, u32), NavMeshDeserializeError> {
    let cluster_count = cursor.read_u32()?;
    let cluster_ids_len = cursor.read_u32()? as usize;
    let mut cluster_ids = Vec::with_capacity(cluster_ids_len);
    for _ in 0..cluster_ids_len {
        cluster_ids.push(cursor.read_u16()?);
    }
    let offsets_len = cursor.read_u32()? as usize;
    let mut offsets = Vec::with_capacity(offsets_len);
    for _ in 0..offsets_len {
        offsets.push(cursor.read_u32()?);
    }
    let portal_count = cursor.read_u32()? as usize;
    let mut portals = Vec::with_capacity(portal_count);
    for _ in 0..portal_count {
        let from_cluster = cursor.read_u16()?;
        let to_cluster = cursor.read_u16()?;
        let from_polygon = cursor.read_u32()?;
        let to_polygon = cursor.read_u32()?;
        let midpoint = cursor.read_vec3()?;
        portals.push(ClusterPortal {
            from_cluster,
            to_cluster,
            from_polygon,
            to_polygon,
            midpoint,
        });
    }
    Ok((cluster_ids, offsets, portals, cluster_count))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_size_matches_constant() {
        let navmesh = NavMesh3D::new(0);
        let buf = write_navmesh(&navmesh);
        // Empty navmesh body is HEADER + 4 (detail_tri_count) + 4 (area_ids_len)
        // + 4 (bvh_count) = HEADER + 12. The header must be the first HEADER_SIZE
        // bytes.
        assert!(buf.len() >= HEADER_SIZE);
        assert_eq!(&buf[..4], &MAGIC);
    }

    #[test]
    fn polygon_record_size_constant_is_consistent() {
        let mut buf = Vec::new();
        write_polygons(&mut buf, &[NavMeshPolygon::default()]);
        assert_eq!(buf.len(), POLYGON_SIZE);
    }

    #[test]
    fn off_mesh_link_record_size_with_empty_tag_matches_constant() {
        let mut buf = Vec::new();
        write_off_mesh_links(&mut buf, &[OffMeshLink::default()]);
        assert_eq!(buf.len(), OFF_MESH_LINK_FIXED_SIZE);
    }

    #[test]
    fn bvh_node_record_size_constant_is_consistent() {
        let mut buf = Vec::new();
        write_bvh(
            &mut buf,
            &NavBvh {
                nodes: vec![NavBvhNode::default()],
            },
        );
        // 4 bytes (count) + node payload
        assert_eq!(buf.len(), 4 + BVH_NODE_SIZE);
    }
}

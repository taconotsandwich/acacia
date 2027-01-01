//! Round-trip and rejection tests for the ANAV binary format. NavMesh3D fields
//! are `pub(crate)` (immutable from external code), so the
//! `roundtrip_nav_mesh_with_polygons` test constructs a non-empty NavMesh3D by
//! hand-rolling an ANAV blob whose layout matches the writer in
//! `serialize.rs`, then verifying decode -> encode is bit-identical.

use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation3d::nav_mesh::{NavMesh3D, NavMeshPolygon3D};
use acacia_navigation3d::serialize::{
    MAGIC, NAVIGATION_MESH_VERSION, NavMeshDeserializeError, read_nav_mesh, write_nav_mesh,
};
use glam::Vec3;

fn empty_nav_mesh() -> NavMesh3D {
    NavMesh3D::new(NavAgentTypeId::new(0))
}

#[test]
fn roundtrip_empty_nav_mesh() {
    let original = empty_nav_mesh();
    let bytes = write_nav_mesh(&original);
    let decoded = read_nav_mesh(&bytes).expect("empty navmesh should round-trip");
    assert_eq!(original, decoded);
}

#[test]
fn roundtrip_nav_mesh_with_polygons() {
    // Hand-craft a non-empty navmesh by going through the serializer once.
    // First decode an empty navmesh, then write a hand-crafted ANAV blob and
    // verify the decoded result.
    let blob = build_sample_blob();
    let decoded = read_nav_mesh(&blob).expect("sample blob should decode");
    let reencoded = write_nav_mesh(&decoded);
    assert_eq!(blob, reencoded, "decoded -> encoded must produce the same bytes");
    let decoded_again = read_nav_mesh(&reencoded).expect("re-encoded blob should decode");
    assert_eq!(decoded, decoded_again);

    // Sanity-check decoded contents.
    assert_eq!(decoded.agent_type_id(), NavAgentTypeId::new(3));
    assert_eq!(decoded.vertices().len(), 4);
    assert_eq!(decoded.polygons().len(), 2);
    assert_eq!(decoded.off_mesh_links().len(), 1);
    assert_eq!(decoded.area_ids().len(), 2);
    assert_eq!(decoded.bvh().nodes.len(), 1);
}

#[test]
fn rejects_bad_magic() {
    let original = empty_nav_mesh();
    let mut bytes = write_nav_mesh(&original);
    bytes[0] = b'X';
    let err = read_nav_mesh(&bytes).unwrap_err();
    assert_eq!(err, NavMeshDeserializeError::BadMagic);
}

#[test]
fn rejects_unsupported_version() {
    let original = empty_nav_mesh();
    let mut bytes = write_nav_mesh(&original);
    let unsupported = NAVIGATION_MESH_VERSION + 1;
    bytes[4..8].copy_from_slice(&unsupported.to_le_bytes());
    let err = read_nav_mesh(&bytes).unwrap_err();
    assert_eq!(err, NavMeshDeserializeError::UnsupportedVersion(unsupported));
}

#[test]
fn rejects_trailing_body_bytes() {
    let mut bytes = write_nav_mesh(&empty_nav_mesh());
    bytes.push(0);
    assert!(matches!(
        read_nav_mesh(&bytes),
        Err(NavMeshDeserializeError::MalformedBody(_))
    ));
}

#[test]
fn rejects_truncated_header() {
    let original = empty_nav_mesh();
    let bytes = write_nav_mesh(&original);
    let truncated = &bytes[..bytes.len().min(16)];
    let err = read_nav_mesh(truncated).unwrap_err();
    assert_eq!(err, NavMeshDeserializeError::TruncatedHeader);
}

/// Manually build an ANAV blob containing 4 vertices, 2 polygons, 1 off-mesh
/// link, 2 area ids, and 1 BVH node. Matches the on-wire layout in
/// `serialize.rs`.
fn build_sample_blob() -> Vec<u8> {
    let mut buf: Vec<u8> = Vec::new();

    // Header.
    buf.extend_from_slice(&MAGIC);
    buf.extend_from_slice(&NAVIGATION_MESH_VERSION.to_le_bytes());
    buf.extend_from_slice(&3u32.to_le_bytes()); // agent_type_id
    buf.extend_from_slice(&4u32.to_le_bytes()); // num_vertices
    buf.extend_from_slice(&2u32.to_le_bytes()); // num_polygons
    buf.extend_from_slice(&0u32.to_le_bytes()); // num_detail_verts
    buf.extend_from_slice(&1u32.to_le_bytes()); // num_off_mesh_links
    write_vec3(&mut buf, Vec3::new(-1.0, 0.0, -1.0)); // bounds_min
    write_vec3(&mut buf, Vec3::new(1.0, 0.5, 1.0)); // bounds_max

    // 4 vertices.
    write_vec3(&mut buf, Vec3::new(-1.0, 0.0, -1.0));
    write_vec3(&mut buf, Vec3::new(1.0, 0.0, -1.0));
    write_vec3(&mut buf, Vec3::new(1.0, 0.0, 1.0));
    write_vec3(&mut buf, Vec3::new(-1.0, 0.0, 1.0));

    // 2 polygons (triangles).
    write_polygon(&mut buf, &triangle_poly([0, 1, 2], [1, u32::MAX, u32::MAX], 0));
    write_polygon(&mut buf, &triangle_poly([0, 2, 3], [0, u32::MAX, u32::MAX], 0));

    // 0 detail vertices.
    // detail_tri_count
    buf.extend_from_slice(&0u32.to_le_bytes());

    // 1 off-mesh link.
    write_vec3(&mut buf, Vec3::new(0.0, 0.0, 0.0));
    write_vec3(&mut buf, Vec3::new(1.0, 0.0, 1.0));
    buf.push(1); // bidirectional
    buf.push(2); // area
    buf.extend_from_slice(&0.75f32.to_le_bytes()); // width
    let tag = b"jump";
    buf.extend_from_slice(&(tag.len() as u32).to_le_bytes());
    buf.extend_from_slice(tag);

    // 2 area_ids.
    buf.extend_from_slice(&2u32.to_le_bytes());
    buf.push(0);
    buf.push(0);

    // 1 BVH node.
    buf.extend_from_slice(&1u32.to_le_bytes());
    write_vec3(&mut buf, Vec3::new(-1.0, 0.0, -1.0));
    write_vec3(&mut buf, Vec3::new(1.0, 0.5, 1.0));
    buf.extend_from_slice(&0i32.to_le_bytes());

    // Cluster section.
    //
    // The two triangles share an edge so the BFS clustering pass groups them
    // into a single cluster with no portals. We write the exact bytes the
    // writer will re-emit so the decode -> encode round-trip is bit-exact.
    buf.extend_from_slice(&1u32.to_le_bytes()); // cluster_count
    buf.extend_from_slice(&2u32.to_le_bytes()); // cluster_ids_len
    buf.extend_from_slice(&0u16.to_le_bytes()); // poly 0 -> cluster 0
    buf.extend_from_slice(&0u16.to_le_bytes()); // poly 1 -> cluster 0
    buf.extend_from_slice(&2u32.to_le_bytes()); // cluster_portal_offsets_len
    buf.extend_from_slice(&0u32.to_le_bytes()); // offset[0]
    buf.extend_from_slice(&0u32.to_le_bytes()); // offset[1]
    buf.extend_from_slice(&0u32.to_le_bytes()); // cluster_portal_count

    buf
}

fn write_vec3(buf: &mut Vec<u8>, v: Vec3) {
    buf.extend_from_slice(&v.x.to_le_bytes());
    buf.extend_from_slice(&v.y.to_le_bytes());
    buf.extend_from_slice(&v.z.to_le_bytes());
}

fn triangle_poly(verts: [u32; 3], neighbors: [u32; 3], area: u8) -> NavMeshPolygon3D {
    let mut vertex_indices = [u32::MAX; 6];
    vertex_indices[0] = verts[0];
    vertex_indices[1] = verts[1];
    vertex_indices[2] = verts[2];
    let mut ns = [u32::MAX; 6];
    ns[0] = neighbors[0];
    ns[1] = neighbors[1];
    ns[2] = neighbors[2];
    NavMeshPolygon3D {
        vertex_indices,
        neighbors: ns,
        vertex_count: 3,
        area,
    }
}

fn write_polygon(buf: &mut Vec<u8>, poly: &NavMeshPolygon3D) {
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

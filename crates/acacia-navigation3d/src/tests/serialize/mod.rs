use super::*;

#[test]
fn header_size_matches_constant() {
    let nav_mesh = NavMesh3D::new(NavAgentTypeId::new(0));
    let buf = write_nav_mesh(&nav_mesh);
    // Empty navmesh body is HEADER + 4 (detail_tri_count) + 4 (area_ids_len)
    // + 4 (bvh_count) = HEADER + 12. The header must be the first HEADER_SIZE
    // bytes.
    assert!(buf.len() >= HEADER_SIZE);
    assert_eq!(&buf[..4], &MAGIC);
}

#[test]
fn polygon_record_size_constant_is_consistent() {
    let mut buf = Vec::new();
    write_polygons(&mut buf, &[NavMeshPolygon3D::default()]);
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

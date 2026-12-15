use super::*;

#[test]
fn nav_mesh_stats_3d_fields_round_trip() {
    let stats = NavMeshStats3D {
        vertex_count: 10,
        polygon_count: 4,
        off_mesh_link_count: 1,
        estimated_bytes: 1024,
        bounds_min: Vec3::new(-5.0, 0.0, -5.0),
        bounds_max: Vec3::new(5.0, 1.0, 5.0),
    };
    assert_eq!(stats.vertex_count, 10);
    assert_eq!(stats.polygon_count, 4);
    assert_eq!(stats.off_mesh_link_count, 1);
    assert_eq!(stats.estimated_bytes, 1024);
    assert_eq!(stats.bounds_min, Vec3::new(-5.0, 0.0, -5.0));
    assert_eq!(stats.bounds_max, Vec3::new(5.0, 1.0, 5.0));
}

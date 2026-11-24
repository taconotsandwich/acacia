use crate::full::navmesh::bake;
use acacia_editor_play::NavBakeParams;

#[test]
fn a_flat_quad_bakes_a_walkable_navmesh() {
    // A 20x20 ground quad on the Y=0 plane (two triangles), wound so the face
    // normals point up (+Y) and the surface is walkable.
    let report = bake(
        &[
            -10.0, 0.0, -10.0, 10.0, 0.0, -10.0, 10.0, 0.0, 10.0, -10.0, 0.0, 10.0,
        ],
        &[0, 2, 1, 0, 3, 2],
        &NavBakeParams::default(),
    )
    .unwrap();
    assert!(report.polygon_count >= 1, "{report:?}");
    assert!(report.vertex_count >= 3, "{report:?}");
    assert!(report.bounds_min[0] < report.bounds_max[0], "{report:?}");
}

#[test]
fn malformed_geometry_is_refused_with_its_reason() {
    for (vertices, indices, reason) in [
        (vec![], vec![0, 1, 2], "non-empty"),
        (vec![0.0; 9], vec![], "non-empty"),
        (vec![0.0, 0.0], vec![0, 1, 2], "'vertices' length"),
        (vec![0.0; 9], vec![0, 1], "'indices' length"),
        (vec![0.0; 9], vec![0, 1, 3], "out of range"),
    ] {
        let error = bake(&vertices, &indices, &NavBakeParams::default())
            .unwrap_err()
            .to_string();
        assert!(error.contains(reason), "{error}");
    }
}

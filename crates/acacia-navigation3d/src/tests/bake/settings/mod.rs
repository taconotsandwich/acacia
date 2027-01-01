use acacia_core::Vector3;

use super::*;

fn refused_for<T: std::fmt::Debug>(result: Result<T, BakeError3D>, field: &str) {
    match result {
        Err(BakeError3D::InvalidSettings { reason }) => assert!(reason.starts_with(field), "{reason}"),
        other => panic!("expected {field} to be refused, got {other:?}"),
    }
}

#[test]
fn builders_keep_what_they_accept() {
    let bounds = Aabb3D::from_min_max(Vector3::ZERO, Vector3::ONE);
    let settings = NavMeshBakeSettings3D::default()
        .with_cell_size(0.5)
        .and_then(|settings| settings.with_cell_height(0.25))
        .and_then(|settings| settings.with_max_edge_length(0.0))
        .and_then(|settings| settings.with_max_simplification_error(0.0))
        .and_then(|settings| settings.with_max_verts_per_poly(3))
        .and_then(|settings| settings.with_detail_sample_distance(0.0))
        .and_then(|settings| settings.with_detail_sample_max_error(0.0))
        .and_then(|settings| settings.with_bounds(Some(bounds)))
        .unwrap()
        .with_min_region_area(1)
        .with_merge_region_area(2)
        .with_two_sided_surfaces(true);

    assert_eq!(settings.cell_size(), 0.5);
    assert_eq!(settings.cell_height(), 0.25);
    assert_eq!(settings.min_region_area(), 1);
    assert_eq!(settings.merge_region_area(), 2);
    assert_eq!(settings.max_edge_length(), 0.0);
    assert_eq!(settings.max_simplification_error(), 0.0);
    assert_eq!(settings.max_verts_per_poly(), 3);
    assert_eq!(settings.detail_sample_distance(), 0.0);
    assert_eq!(settings.detail_sample_max_error(), 0.0);
    assert_eq!(settings.bounds(), Some(bounds));
    assert!(settings.two_sided_surfaces());
}

#[test]
fn builders_refuse_what_the_baker_cannot_use() {
    let settings = NavMeshBakeSettings3D::default;
    for value in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        refused_for(settings().with_cell_size(value), "cell_size");
        refused_for(settings().with_cell_height(value), "cell_height");
    }
    for value in [-1.0, f32::NAN, f32::INFINITY] {
        refused_for(settings().with_max_edge_length(value), "max_edge_length");
        refused_for(
            settings().with_max_simplification_error(value),
            "max_simplification_error",
        );
        refused_for(settings().with_detail_sample_distance(value), "detail_sample_distance");
        refused_for(
            settings().with_detail_sample_max_error(value),
            "detail_sample_max_error",
        );
    }
    for value in [2, 7] {
        refused_for(settings().with_max_verts_per_poly(value), "max_verts_per_poly");
    }
    refused_for(settings().with_bounds(Some(Aabb3D::EMPTY)), "bounds");
}

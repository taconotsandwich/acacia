use super::*;

#[test]
fn surface_vertex_layout_is_canonical() {
    let layout = SurfaceVertex::layout();
    assert_eq!(SURFACE_VERTEX_STRIDE, 64);
    assert_eq!(layout.array_stride, 64);
    assert_eq!(layout.attributes.len(), 5);
    assert_eq!(layout.attributes[4].offset, 48);
    assert_eq!(layout.attributes[4].shader_location, 4);
}

#[test]
fn generated_tangents_preserve_mirrored_handedness() {
    let tangents = generate_tangents(
        &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        &[[0.0, 0.0, 1.0]; 3],
        &[[0.0, 0.0], [0.0, 1.0], [1.0, 0.0]],
        &[0, 1, 2],
    );
    assert_eq!(tangents.len(), 3);
    assert!(tangents.iter().all(|tangent| tangent[3] < 0.0));
}

#[test]
fn normals_follow_deformed_triangle() {
    let normals = generate_normals(
        &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
        &[0, 1, 2],
    );
    assert!(normals.iter().all(|normal| *normal == [0.0, -1.0, 0.0]));
}

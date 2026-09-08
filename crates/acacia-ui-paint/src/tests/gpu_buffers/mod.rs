use super::*;

#[test]
fn view_matrix_key_tracks_bitwise_matrix_changes() {
    let first = orthographic_2d(800.0, 600.0);
    let same = orthographic_2d(800.0, 600.0);
    let resized = orthographic_2d(1024.0, 600.0);

    assert_eq!(view_matrix_key(&first), view_matrix_key(&same));
    assert_ne!(view_matrix_key(&first), view_matrix_key(&resized));
}

#[test]
fn cache_bytes_changed_skips_identical_payloads() {
    let mut cache = Vec::new();
    assert!(cache_bytes_changed(&mut cache, &[1, 2, 3]));
    assert!(!cache_bytes_changed(&mut cache, &[1, 2, 3]));
    assert!(cache_bytes_changed(&mut cache, &[1, 2, 4]));
    assert_eq!(cache, vec![1, 2, 4]);
}

/// The bytes supplied to WGSL carry padded matrix columns and all four
/// fields without overwriting one another.
#[test]
fn planar_color_bytes_match_the_shader_uniform_layout() {
    let uniform = super::planar::color_uniform(crate::UiDynamicPlanarFrame {
        y: &[],
        u: &[],
        v: &[],
        y_stride: 0,
        uv_stride: 0,
        yuv_conversion_matrix: [11.0; 16],
        gamut_conversion_matrix: [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0],
        src_transfer_function: [12.0; 4],
        sample_transform: [13.0; 6],
    });
    assert_eq!(&uniform[..16], &[11.0; 16]);
    assert_eq!(
        &uniform[16..28],
        &[1.0, 2.0, 3.0, 0.0, 4.0, 5.0, 6.0, 0.0, 7.0, 8.0, 9.0, 0.0]
    );
    assert_eq!(&uniform[28..32], &[12.0; 4]);
    assert_eq!(&uniform[32..38], &[13.0; 6]);
    assert_eq!(&uniform[38..], &[0.0; 2]);
    assert_eq!(std::mem::size_of_val(&uniform), 160);
}

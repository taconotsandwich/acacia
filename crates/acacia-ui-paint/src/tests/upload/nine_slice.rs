use super::*;

use crate::batch::NineSliceSource;
use crate::upload::assets::ordinary_image_resolution;
use crate::upload::instances::nine_slice_instance_uvs;

fn approx(a: f32, b: f32) {
    assert!((a - b).abs() < 1e-4, "expected {b}, got {a}");
}

fn approx_pt(a: [f32; 2], b: [f32; 2]) {
    approx(a[0], b[0]);
    approx(a[1], b[1]);
}

fn uniform_slices(value: f32, percent: bool) -> NineSliceSource {
    NineSliceSource {
        slices: [value; 4],
        percent: [percent; 4],
    }
}

#[test]
fn ordinary_image_resolution_carries_full_uv_and_natural_size() {
    let image = acacia_image::Texture {
        width: 96,
        height: 48,
        format: acacia_image::ImageFormat::Rgba8,
        data: Vec::new(),
        mips: Vec::new(),
    };

    assert_eq!(
        ordinary_image_resolution(&image),
        ResolvedUiImage {
            uv_min: [0.0, 0.0],
            uv_max: [1.0, 1.0],
            size_px: [96.0, 48.0],
        }
    );
}

#[test]
fn nine_slice_instance_uvs_maps_full_texture() {
    let resolved = ResolvedUiImage {
        uv_min: [0.0, 0.0],
        uv_max: [1.0, 1.0],
        size_px: [100.0, 100.0],
    };
    let uvs = nine_slice_instance_uvs(resolved, &uniform_slices(10.0, false));

    // Fractions 0.1 -> boundaries [0, 0.1, 0.9, 1].
    approx_pt(uvs[0].0, [0.0, 0.0]);
    approx_pt(uvs[0].1, [0.1, 0.1]);
    approx_pt(uvs[1].0, [0.1, 0.0]);
    approx_pt(uvs[1].1, [0.9, 0.1]);
    approx_pt(uvs[2].0, [0.9, 0.0]);
    approx_pt(uvs[2].1, [1.0, 0.1]);
    approx_pt(uvs[4].0, [0.1, 0.1]);
    approx_pt(uvs[4].1, [0.9, 0.9]);
    approx_pt(uvs[8].0, [0.9, 0.9]);
    approx_pt(uvs[8].1, [1.0, 1.0]);
}

#[test]
fn nine_slice_instance_uvs_maps_into_atlas_subrect() {
    // A 64x64 sprite packed into a quarter of the atlas; 16px slices -> 0.25.
    let resolved = ResolvedUiImage {
        uv_min: [0.25, 0.5],
        uv_max: [0.5, 0.75],
        size_px: [64.0, 64.0],
    };
    let uvs = nine_slice_instance_uvs(resolved, &uniform_slices(16.0, false));

    // ax(t) = 0.25 + 0.25*t, ay(t) = 0.5 + 0.25*t; boundaries at t in {0,.25,.75,1}.
    approx_pt(uvs[0].0, [0.25, 0.5]);
    approx_pt(uvs[0].1, [0.3125, 0.5625]);
    approx_pt(uvs[8].0, [0.4375, 0.6875]);
    approx_pt(uvs[8].1, [0.5, 0.75]);
    // Never escapes the atlas sub-rect.
    for (uv_min, uv_max) in &uvs {
        assert!(uv_min[0] >= 0.25 - 1e-4 && uv_max[0] <= 0.5 + 1e-4);
        assert!(uv_min[1] >= 0.5 - 1e-4 && uv_max[1] <= 0.75 + 1e-4);
    }
}

#[test]
fn nine_slice_instance_uvs_percent_is_size_independent() {
    // Percentage slices do not need the source pixel size: `size_px` is unknown
    // (zero) here yet the fractions still resolve to 25%.
    let resolved = ResolvedUiImage {
        uv_min: [0.0, 0.0],
        uv_max: [1.0, 1.0],
        size_px: [0.0, 0.0],
    };
    let uvs = nine_slice_instance_uvs(resolved, &uniform_slices(25.0, true));
    approx_pt(uvs[0].0, [0.0, 0.0]);
    approx_pt(uvs[0].1, [0.25, 0.25]);
    approx_pt(uvs[4].0, [0.25, 0.25]);
    approx_pt(uvs[4].1, [0.75, 0.75]);
}

#[test]
fn nine_slice_instance_uvs_shrinks_overlapping_source_insets() {
    // 60px slices on a 100px-wide source -> 0.6 each; opposite pair sums to 1.2
    // and is scaled to 0.5 each, collapsing the middle source column.
    let resolved = ResolvedUiImage {
        uv_min: [0.0, 0.0],
        uv_max: [1.0, 1.0],
        size_px: [100.0, 100.0],
    };
    let uvs = nine_slice_instance_uvs(resolved, &uniform_slices(60.0, false));
    // Left column ends at 0.5, right column begins at 0.5: zero-width middle.
    approx(uvs[0].1[0], 0.5);
    approx(uvs[1].0[0], 0.5);
    approx(uvs[1].1[0], 0.5);
    approx(uvs[2].0[0], 0.5);
}

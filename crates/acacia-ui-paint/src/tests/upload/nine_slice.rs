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
    let image = acacia_image::engine::texture_new(96, 48, acacia_image::ImageFormat::Rgba8, Vec::new(), Vec::new());

    assert_eq!(
        ordinary_image_resolution(&image),
        ResolvedUIImage {
            uv_min: [0.0, 0.0],
            uv_max: [1.0, 1.0],
            size_px: [96.0, 48.0],
        }
    );
}

#[test]
fn nine_slice_instance_uvs_maps_full_texture() {
    let resolved = ResolvedUIImage {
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
    let resolved = ResolvedUIImage {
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
    let resolved = ResolvedUIImage {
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
    let resolved = ResolvedUIImage {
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

fn build_nine_slice_draw_list(xs: [f32; 4], ys: [f32; 4], fill: bool, transform: Option<[f32; 16]>) -> UIDrawList {
    let mut draw_list = UIDrawList::new();
    for row in 0..3 {
        for col in 0..3 {
            let size = if row == 1 && col == 1 && !fill {
                [0.0, 0.0]
            } else {
                [(xs[col + 1] - xs[col]).max(0.0), (ys[row + 1] - ys[row]).max(0.0)]
            };
            draw_list.image_instances.push(UIImageDrawInstance {
                instance: UITextInstance {
                    position: [xs[col], ys[row]],
                    size,
                    uv_min: [0.0, 0.0],
                    uv_max: [1.0, 1.0],
                    color: [1.0; 4],
                },
                placement: UIImagePlacement::Authored,
            });
        }
    }
    draw_list.batches.push(UIBatch {
        transform,
        view_slot: u32::from(transform.is_some()),
        ..image_batch("frame", 0, 9)
    });
    draw_list.nine_slice.insert(0, uniform_slices(2.0, false));
    draw_list
}

#[test]
fn nine_slice_upload_snaps_shared_grid_edges_and_tile_sizes_without_seams() {
    // Choose x0 = -1.7_f32 and x1 = 2.5_f32 where IEEE-754 `x0 + (x1 - x0)` is
    // 2.4999998 (< 2.5), proving shared grid lines never tear apart at 0.5 ties.
    let xs = [-1.7_f32, 2.5, 18.6, 22.4];
    let ys = [8.5_f32, 12.3, 24.7, 28.5];
    assert!(xs[0] + (xs[1] - xs[0]) < 2.5);

    let mut resolved = HashMap::new();
    resolved.insert(
        UIImageSource::Key("frame".to_string()),
        ResolvedUIImage {
            uv_min: [0.0, 0.0],
            uv_max: [1.0, 1.0],
            size_px: [6.0, 6.0],
        },
    );

    for (grid, transform) in [
        (UIPixelGrid::CANVAS, None),
        (
            UIPixelGrid {
                scale: [1.25; 2],
                offset: [8.0, 4.0],
            },
            None,
        ),
        (
            UIPixelGrid {
                scale: [2.0; 2],
                offset: [0.0, 0.0],
            },
            Some(affine([2.0, 0.0, 0.0, 2.0, 0.25, 0.5])),
        ),
    ] {
        for fill in [true, false] {
            let draw_list = build_nine_slice_draw_list(xs, ys, fill, transform);
            let mut instances = Vec::new();
            resolved_ui_image_instances_into(&draw_list, &resolved, &HashMap::new(), &[grid], &mut instances);
            assert_eq!(instances.len(), 9);

            let effective = crate::pixel_grid::uniform_pixel_grid(grid.through(transform).unwrap()).unwrap();
            for row in 0..3 {
                for col in 0..3 {
                    let idx = row * 3 + col;
                    let inst = instances[idx];
                    assert_eq!(inst.tile_origin, [0.0, 0.0]);
                    assert_eq!(inst.tile_size, inst.size);
                    if row == 1 && col == 1 && !fill {
                        assert_eq!(inst.size, [0.0, 0.0]);
                        continue;
                    }
                    for axis in 0..2 {
                        let start_px = inst.position[axis] * effective.scale[axis] + effective.offset[axis];
                        let end_px =
                            (inst.position[axis] + inst.size[axis]) * effective.scale[axis] + effective.offset[axis];
                        approx(start_px, start_px.round());
                        approx(end_px, end_px.round());
                    }
                }
                approx(
                    instances[row * 3].position[0] + instances[row * 3].size[0],
                    instances[row * 3 + 1].position[0],
                );
                let mid_w = if row == 1 && !fill {
                    instances[1].size[0]
                } else {
                    instances[row * 3 + 1].size[0]
                };
                approx(
                    instances[row * 3 + 1].position[0] + mid_w,
                    instances[row * 3 + 2].position[0],
                );
            }
            for col in 0..3 {
                approx(
                    instances[col].position[1] + instances[col].size[1],
                    instances[3 + col].position[1],
                );
                let mid_h = if col == 1 && !fill {
                    instances[3].size[1]
                } else {
                    instances[3 + col].size[1]
                };
                approx(instances[3 + col].position[1] + mid_h, instances[6 + col].position[1]);
            }
        }
    }
}

#[test]
fn rotated_skewed_nonuniform_and_tilted_nine_slices_keep_authored_quads() {
    let xs = [8.6_f32, 12.6, 24.6, 28.6];
    let ys = [12.6_f32, 16.6, 24.6, 28.6];
    let mut resolved = HashMap::new();
    resolved.insert(
        UIImageSource::Key("frame".to_string()),
        ResolvedUIImage {
            uv_min: [0.0, 0.0],
            uv_max: [1.0, 1.0],
            size_px: [6.0, 6.0],
        },
    );

    for transform in [
        affine([0.6, 0.8, -0.8, 0.6, 0.0, 0.0]),
        affine([1.0, 0.2, 0.0, 1.0, 0.0, 0.0]),
        affine([1.0, 0.0, 0.0, 2.0, 0.0, 0.0]),
        tilted(),
    ] {
        let draw_list = build_nine_slice_draw_list(xs, ys, true, Some(transform));
        let mut instances = Vec::new();
        resolved_ui_image_instances_into(
            &draw_list,
            &resolved,
            &HashMap::new(),
            &[UIPixelGrid {
                scale: [2.0; 2],
                offset: [0.0; 2],
            }],
            &mut instances,
        );
        for (authored, gpu) in draw_list.image_instances.iter().zip(&instances) {
            assert_eq!(gpu.position, authored.instance.position);
            assert_eq!(gpu.size, authored.instance.size);
            assert_eq!(gpu.tile_size, authored.instance.size);
        }
    }
}

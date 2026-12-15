use super::background::resolve_background_image_layout;
use super::fit::{resolve_object_image_layout, resolve_sampled_picture, snap_to_pixels};
use super::resolvers::ResolvedUIImage;
use crate::UIPixelGrid;
use crate::batch::{BatchKind, NineSliceSource, UIDrawList};
use crate::instance::{UIImageGpuInstance, UIImagePlacement, UIImageSource};
use std::collections::HashMap;

/// Turn the frame's painted image instances into the GPU instances the shader
/// reads, with every source's UV rect and natural size folded in.
///
/// `sample_transforms` holds the transform from quad to plane of every planar
/// source the frame draws, which is where its owner put the picture.
/// `pixel_grids` holds, by batch, the grid of the attachment the batch is
/// drawn into, which is where a fitted box is rounded onto whole pixels.
pub(super) fn resolved_ui_image_instances_into(
    draw_list: &UIDrawList,
    resolved_images: &HashMap<UIImageSource, ResolvedUIImage>,
    sample_transforms: &HashMap<UIImageSource, [f32; 6]>,
    pixel_grids: &[UIPixelGrid],
    output: &mut Vec<UIImageGpuInstance>,
) {
    output.clear();
    output.extend(draw_list.image_instances.iter().enumerate().map(|(index, image)| {
        let mut gpu = UIImageGpuInstance::direct(image.instance);
        if let Some(radii) = draw_list.image_corner_radii.get(&index) {
            gpu.corner_radii_x = radii.map(|radius| radius[0]);
            gpu.corner_radii_y = radii.map(|radius| radius[1]);
        }
        gpu
    }));
    resolve_ui_image_instances_in_place(draw_list, resolved_images, sample_transforms, pixel_grids, output);
}

fn resolve_ui_image_instances_in_place(
    draw_list: &UIDrawList,
    resolved_images: &HashMap<UIImageSource, ResolvedUIImage>,
    sample_transforms: &HashMap<UIImageSource, [f32; 6]>,
    pixel_grids: &[UIPixelGrid],
    instances: &mut [UIImageGpuInstance],
) {
    for (idx, batch) in draw_list.batches.iter().enumerate() {
        if batch.kind != BatchKind::Image || batch.instance_count == 0 {
            continue;
        }
        let Some(source) = batch.image_source.as_ref() else {
            continue;
        };
        // Both source kinds answer here: a catalog key through the asset
        // resolvers, a dynamic source through the extent of the texture its
        // owner's last frame landed in. A source that has answered with
        // neither is absent, which leaves its UVs at 0..1 and its natural size
        // unknown, and an unknown natural size fits to the quad.
        let resolved = resolved_images.get(source).copied();
        let to_pixels = pixel_grids
            .get(idx)
            .copied()
            .unwrap_or(UIPixelGrid::CANVAS)
            .through(batch.transform);
        let start = batch.instance_start as usize;
        let end = start.saturating_add(batch.instance_count as usize).min(instances.len());

        // Nine-slice batches carry exactly nine instances; map each to its
        // source sub-rect. Anything else (a plain full-image quad) takes the
        // resolved atlas rect directly.
        if let (Some(source), Some(resolved)) = (draw_list.nine_slice.get(&idx), resolved)
            && end - start == 9
        {
            let uvs = nine_slice_instance_uvs(resolved, source);
            for (instance, (uv_min, uv_max)) in instances[start..end].iter_mut().zip(uvs.iter()) {
                instance.uv_min = *uv_min;
                instance.uv_max = *uv_max;
            }
            continue;
        }

        for (draw_instance, instance) in draw_list.image_instances[start..end]
            .iter()
            .zip(&mut instances[start..end])
        {
            if let Some(resolved) = resolved {
                instance.uv_min = resolved.uv_min;
                instance.uv_max = resolved.uv_max;
            }
            let natural_size = resolved.map(|image| image.size_px).unwrap_or([0.0, 0.0]);
            match draw_instance.placement {
                UIImagePlacement::Background(layout) => {
                    resolve_background_image_layout(instance, layout, natural_size);
                    snap_to_pixels(instance, to_pixels);
                }
                UIImagePlacement::Object(layout) => {
                    resolve_object_image_layout(instance, layout, natural_size);
                    snap_to_pixels(instance, to_pixels);
                }
                // The quad and the UVs are the ones the caller built, unless
                // they frame a planar picture its owner fitted.
                UIImagePlacement::Authored => {
                    if let Some(&transform) = sample_transforms.get(source) {
                        resolve_sampled_picture(instance, transform);
                        snap_to_pixels(instance, to_pixels);
                    }
                }
            }
        }
    }
}

/// Compute per-instance source UV sub-rects for a nine-slice image batch.
///
/// Returns nine `(uv_min, uv_max)` pairs in row-major order (top-left …
/// bottom-right), each mapped into the resolved atlas rect. Slice insets are
/// converted to source fractions (percentages directly; pixels via the source's
/// natural size in `resolved.size_px`) and clamped so opposite insets never
/// overlap, mirroring the destination-side reduction rule.
pub(super) fn nine_slice_instance_uvs(
    resolved: ResolvedUIImage,
    source: &NineSliceSource,
) -> [([f32; 2], [f32; 2]); 9] {
    let frac = |value: f32, percent: bool, dim: f32| -> f32 {
        let f = if percent {
            value / 100.0
        } else if dim > 0.0 {
            value / dim
        } else {
            0.0
        };
        f.clamp(0.0, 1.0)
    };
    let ft = frac(source.slices[0], source.percent[0], resolved.size_px[1]);
    let fr = frac(source.slices[1], source.percent[1], resolved.size_px[0]);
    let fb = frac(source.slices[2], source.percent[2], resolved.size_px[1]);
    let fl = frac(source.slices[3], source.percent[3], resolved.size_px[0]);

    let shrink = |a: f32, b: f32| -> (f32, f32) {
        let sum = a + b;
        if sum > 1.0 { (a / sum, b / sum) } else { (a, b) }
    };
    let (fl, fr) = shrink(fl, fr);
    let (ft, fb) = shrink(ft, fb);

    // Local column/row boundary fractions in [0, 1].
    let cx = [0.0, fl, 1.0 - fr, 1.0];
    let ry = [0.0, ft, 1.0 - fb, 1.0];

    let ax = |t: f32| resolved.uv_min[0] + (resolved.uv_max[0] - resolved.uv_min[0]) * t;
    let ay = |t: f32| resolved.uv_min[1] + (resolved.uv_max[1] - resolved.uv_min[1]) * t;

    let mut out = [([0.0, 0.0], [0.0, 0.0]); 9];
    for row in 0..3 {
        for col in 0..3 {
            let i = row * 3 + col;
            out[i] = ([ax(cx[col]), ay(ry[row])], [ax(cx[col + 1]), ay(ry[row + 1])]);
        }
    }
    out
}

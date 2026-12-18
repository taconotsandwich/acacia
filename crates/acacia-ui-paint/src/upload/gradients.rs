//! Resolving a gradient draw instance against its own quad.

use acacia_ecs::World;

use crate::UIPixelGrid;
use crate::batch::{BatchKind, UIDrawList};
use crate::gradient::GradientGeometry;
use crate::instance::{
    UI_GRADIENT_CONIC, UI_GRADIENT_LINEAR, UI_GRADIENT_RADIAL, UIGradientDrawInstance, UIGradientGpuInstance,
};

/// Turn every gradient in a draw list into the instance its shader reads.
pub(super) fn gradient_gpu_instances_into(instances: &[UIGradientDrawInstance], out: &mut Vec<UIGradientGpuInstance>) {
    out.clear();
    out.extend(instances.iter().map(gradient_gpu_instance));
}

/// Put the quad of every gradient `draw_list` draws on whole pixels of the
/// grid its batch lands on, as a box's flat background is put there, and
/// work its line out again for the quad it now fills. `out` holds what
/// [`gradient_gpu_instances_into`] made of the same draw list.
pub(super) fn snap_gradient_quads(
    world: &World,
    draw_list: &UIDrawList,
    pixel_grids: &[UIPixelGrid],
    out: &mut [UIGradientGpuInstance],
) {
    for (index, batch) in draw_list.batches.iter().enumerate() {
        if batch.kind != BatchKind::Gradient {
            continue;
        }
        let Some(grid) = super::text::batch_pixel_grid(world, draw_list, pixel_grids, index) else {
            continue;
        };
        let end = (batch.instance_start as usize)
            .saturating_add(batch.instance_count as usize)
            .min(out.len())
            .min(draw_list.gradient_instances.len());
        let start = (batch.instance_start as usize).min(end);
        for (instance, gpu) in draw_list.gradient_instances[start..end]
            .iter()
            .zip(&mut out[start..end])
        {
            let mut snapped = *instance;
            grid.snap_box(&mut snapped.position, &mut snapped.size);
            *gpu = gradient_gpu_instance(&snapped);
        }
    }
}

fn gradient_gpu_instance(instance: &UIGradientDrawInstance) -> UIGradientGpuInstance {
    let line = instance.geometry.line(instance.size);
    UIGradientGpuInstance {
        position: instance.position,
        size: instance.size,
        corner_radii: instance.corner_radii,
        color: instance.color,
        origin: line.origin,
        extent: line.extent,
        kind: match instance.geometry {
            GradientGeometry::Linear { .. } => UI_GRADIENT_LINEAR,
            GradientGeometry::Radial { .. } => UI_GRADIENT_RADIAL,
            GradientGeometry::Conic { .. } => UI_GRADIENT_CONIC,
        },
        stop_start: instance.stop_start,
        stop_count: instance.stop_count,
        repeating: u32::from(instance.repeating),
        color_space: instance.color_space.shader_code(),
        _padding: [0; 3],
    }
}

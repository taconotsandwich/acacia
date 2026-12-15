//! Resolving a gradient draw instance against its own quad.

use crate::gradient::GradientGeometry;
use crate::instance::{
    UI_GRADIENT_CONIC, UI_GRADIENT_LINEAR, UI_GRADIENT_RADIAL, UIGradientDrawInstance, UIGradientGpuInstance,
};

/// Turn every gradient in a draw list into the instance its shader reads.
pub(super) fn gradient_gpu_instances_into(instances: &[UIGradientDrawInstance], out: &mut Vec<UIGradientGpuInstance>) {
    out.clear();
    out.extend(instances.iter().map(gradient_gpu_instance));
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

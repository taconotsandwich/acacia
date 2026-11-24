//! Resolving a gradient draw instance against its own quad.
//!
//! A gradient reaches upload as a quad, a colour line described in the terms
//! the author wrote it in, and the ramp row its colours were rasterized into.
//! What the shader needs instead is that line placed in the quad, because the
//! placement is what the box decides: the same gradient is a different line in
//! a wide element than in a tall one, and neither the ramp nor the authored
//! description knows the size. Resolving it here rather than in the shader also
//! keeps every geometry on one pipeline -- a projection, a distance and an
//! angle measure read the same two vectors.

use crate::gradient::GradientGeometry;
use crate::instance::{
    UI_GRADIENT_CONIC, UI_GRADIENT_LINEAR, UI_GRADIENT_RADIAL, UiGradientDrawInstance,
    UiGradientGpuInstance,
};

/// Turn every gradient in a draw list into the instance its shader reads.
pub(super) fn gradient_gpu_instances_into(
    instances: &[UiGradientDrawInstance],
    out: &mut Vec<UiGradientGpuInstance>,
) {
    out.clear();
    out.extend(instances.iter().map(gradient_gpu_instance));
}

fn gradient_gpu_instance(instance: &UiGradientDrawInstance) -> UiGradientGpuInstance {
    let line = instance.geometry.line(instance.size);
    UiGradientGpuInstance {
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
        ramp_row: instance.ramp_row,
        _padding: [0; 2],
    }
}

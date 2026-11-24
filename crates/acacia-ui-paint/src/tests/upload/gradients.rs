use super::*;

use acacia_ui_api::{UiAngle, UiRadialGradientShape};

use crate::gradient::GradientGeometry;
use crate::instance::{
    UI_GRADIENT_CONIC, UI_GRADIENT_LINEAR, UI_GRADIENT_RADIAL, UiGradientDrawInstance,
    UiGradientGpuInstance,
};

fn draw_instance(geometry: GradientGeometry, ramp_row: u32) -> UiGradientDrawInstance {
    UiGradientDrawInstance {
        position: [10.0, 20.0],
        size: [100.0, 60.0],
        corner_radii: [4.0, 5.0, 6.0, 7.0],
        color: [1.0, 1.0, 1.0, 0.5],
        geometry,
        ramp_row,
    }
}

/// The instance the shader reads is 80 bytes with nothing implicit in it: the
/// WGSL struct mirrors these offsets, so a field added on one side without the
/// other stops matching here rather than in a frame nobody looks at.
#[test]
fn a_gradient_instance_is_the_size_its_shader_reads() {
    assert_eq!(std::mem::size_of::<UiGradientGpuInstance>(), 80);
}

/// Everything the box decides is resolved before the GPU sees it: the quad, the
/// colour line placed in that quad, and which of the two ways to read it. The
/// ramp row is carried through untouched, because the store already decided it.
#[test]
fn a_gradient_reaches_the_gpu_with_its_line_already_placed() {
    let mut out = Vec::new();
    gradient_gpu_instances_into(
        &[draw_instance(
            GradientGeometry::Linear {
                angle: UiAngle::ZERO,
            },
            7,
        )],
        &mut out,
    );

    assert_eq!(out.len(), 1);
    let instance = out[0];
    assert_eq!(instance.position, [10.0, 20.0]);
    assert_eq!(instance.size, [100.0, 60.0]);
    assert_eq!(instance.corner_radii, [4.0, 5.0, 6.0, 7.0]);
    assert_eq!(instance.color, [1.0, 1.0, 1.0, 0.5]);
    assert_eq!(instance.kind, UI_GRADIENT_LINEAR);
    assert_eq!(instance.ramp_row, 7, "the store's row, not a new one");
    assert_eq!(instance.origin, [50.0, 60.0], "an upright line starts low");
    assert_eq!(instance.extent, [0.0, -60.0], "and ends high");
    assert_eq!(instance._padding, [0, 0]);
}

/// The two geometries share an instance and a pipeline, and are told apart by
/// the one field that says how to read the line.
#[test]
fn a_radial_gradient_is_the_same_instance_read_differently() {
    let mut out = Vec::new();
    gradient_gpu_instances_into(
        &[draw_instance(
            GradientGeometry::Radial {
                shape: UiRadialGradientShape::Circle,
                center: [0.5, 0.5],
            },
            3,
        )],
        &mut out,
    );

    assert_eq!(out[0].kind, UI_GRADIENT_RADIAL);
    assert_eq!(out[0].origin, [50.0, 30.0], "the centre of the box");
    assert_eq!(out[0].ramp_row, 3);
}

/// A conic gradient is a third reading of the same instance: around its
/// centre, from the direction it starts in.
#[test]
fn a_conic_gradient_is_read_around_its_centre() {
    let mut out = Vec::new();
    gradient_gpu_instances_into(
        &[draw_instance(
            GradientGeometry::Conic {
                from: UiAngle::ZERO,
                center: [0.25, 0.5],
            },
            2,
        )],
        &mut out,
    );

    assert_eq!(out[0].kind, UI_GRADIENT_CONIC);
    assert_eq!(out[0].origin, [25.0, 30.0], "the centre it was given");
    assert_eq!(out[0].extent, [0.0, -1.0], "starting straight up");
    assert_eq!(out[0].ramp_row, 2);
}

/// The destination is scratch that lives across frames, so a frame that drew
/// no gradients must leave nothing of the last one behind.
#[test]
fn a_frame_without_gradients_clears_the_scratch() {
    let mut out = Vec::new();
    gradient_gpu_instances_into(
        &[draw_instance(
            GradientGeometry::Linear {
                angle: UiAngle::ZERO,
            },
            0,
        )],
        &mut out,
    );
    assert_eq!(out.len(), 1);

    gradient_gpu_instances_into(&[], &mut out);
    assert!(out.is_empty(), "last frame's gradient is gone");
}

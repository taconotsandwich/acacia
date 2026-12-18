use super::*;
use acacia_ui_api::{UIAngle, UIRadialGradientShape};

use crate::gradient::{GradientColorSpace, GradientGeometry};
use crate::instance::{
    UI_GRADIENT_CONIC, UI_GRADIENT_LINEAR, UI_GRADIENT_RADIAL, UIGradientDrawInstance, UIGradientGpuInstance,
    UIGradientStopGpu,
};

fn draw_instance(geometry: GradientGeometry, stop_start: u32, stop_count: u32) -> UIGradientDrawInstance {
    UIGradientDrawInstance {
        position: [10.0, 20.0],
        size: [100.0, 60.0],
        corner_radii: [4.0, 5.0, 6.0, 7.0],
        color: [1.0, 1.0, 1.0, 0.5],
        geometry,
        stop_start,
        stop_count,
        repeating: false,
        color_space: GradientColorSpace::Srgb,
    }
}

/// Both the GPU gradient instance (96 bytes) and stop element (32 bytes) match
/// the WGSL storage buffer layouts without implicit padding.
#[test]
fn gradient_gpu_structs_match_shader_storage_layouts() {
    assert_eq!(std::mem::size_of::<UIGradientGpuInstance>(), 96);
    assert_eq!(std::mem::size_of::<UIGradientStopGpu>(), 32);
    assert_eq!(std::mem::offset_of!(UIGradientStopGpu, color), 0);
    assert_eq!(std::mem::offset_of!(UIGradientStopGpu, offset), 16);
    assert_eq!(std::mem::offset_of!(UIGradientGpuInstance, stop_start), 68);
    assert_eq!(std::mem::offset_of!(UIGradientGpuInstance, stop_count), 72);
    assert_eq!(std::mem::offset_of!(UIGradientGpuInstance, repeating), 76);
    assert_eq!(std::mem::offset_of!(UIGradientGpuInstance, color_space), 80);
}

#[test]
fn a_gradient_reaches_the_gpu_with_its_line_and_stop_range() {
    let mut out = Vec::new();
    let mut inst = draw_instance(GradientGeometry::Linear { angle: UIAngle::ZERO }, 7, 3);
    inst.repeating = true;
    inst.color_space = GradientColorSpace::Oklab;
    gradient_gpu_instances_into(&[inst], &mut out);

    assert_eq!(out.len(), 1);
    let instance = out[0];
    assert_eq!(instance.position, [10.0, 20.0]);
    assert_eq!(instance.size, [100.0, 60.0]);
    assert_eq!(instance.corner_radii, [4.0, 5.0, 6.0, 7.0]);
    assert_eq!(instance.color, [1.0, 1.0, 1.0, 0.5]);
    assert_eq!(instance.kind, UI_GRADIENT_LINEAR);
    assert_eq!(instance.stop_start, 7);
    assert_eq!(instance.stop_count, 3);
    assert_eq!(instance.repeating, 1);
    assert_eq!(instance.color_space, GradientColorSpace::Oklab.shader_code());
    assert_eq!(instance.origin, [50.0, 60.0], "an upright line starts low");
    assert_eq!(instance.extent, [0.0, -60.0], "and ends high");
    assert_eq!(instance._padding, [0, 0, 0]);
}

#[test]
fn a_radial_gradient_is_the_same_instance_read_differently() {
    let mut out = Vec::new();
    gradient_gpu_instances_into(
        &[draw_instance(
            GradientGeometry::Radial {
                shape: UIRadialGradientShape::Circle,
                center: [0.5, 0.5],
            },
            3,
            2,
        )],
        &mut out,
    );

    assert_eq!(out[0].kind, UI_GRADIENT_RADIAL);
    assert_eq!(out[0].origin, [50.0, 30.0], "the centre of the box");
    assert_eq!(out[0].stop_start, 3);
    assert_eq!(out[0].stop_count, 2);
}

#[test]
fn a_conic_gradient_is_read_around_its_centre() {
    let mut out = Vec::new();
    gradient_gpu_instances_into(
        &[draw_instance(
            GradientGeometry::Conic {
                from: UIAngle::ZERO,
                center: [0.25, 0.5],
            },
            2,
            4,
        )],
        &mut out,
    );

    assert_eq!(out[0].kind, UI_GRADIENT_CONIC);
    assert_eq!(out[0].origin, [25.0, 30.0], "the centre it was given");
    assert_eq!(out[0].extent, [0.0, -1.0], "starting straight up");
    assert_eq!(out[0].stop_start, 2);
    assert_eq!(out[0].stop_count, 4);
}

#[test]
fn a_frame_without_gradients_clears_the_scratch() {
    let mut out = Vec::new();
    gradient_gpu_instances_into(
        &[draw_instance(GradientGeometry::Linear { angle: UIAngle::ZERO }, 0, 2)],
        &mut out,
    );
    assert_eq!(out.len(), 1);

    gradient_gpu_instances_into(&[], &mut out);
    assert!(out.is_empty(), "last frame's gradient is gone");
}

/// A gradient background lands on the whole pixels a flat one would, and
/// its line runs across the quad it now fills.
#[test]
fn a_gradient_quad_lands_on_whole_pixels_with_its_line_across_the_snapped_quad() {
    let mut list = UIDrawList::new();
    let mut instance = draw_instance(
        GradientGeometry::Linear {
            angle: UIAngle {
                radians: std::f32::consts::FRAC_PI_2,
            },
        },
        0,
        2,
    );
    instance.position = [10.4, 20.3];
    instance.size = [100.2, 59.9];
    list.gradient_instances.push(instance);
    list.batches.push(UIBatch {
        kind: BatchKind::Gradient,
        instance_start: 0,
        instance_count: 1,
        clip: ClipId::ROOT,
        image_source: None,
        image_sampler: Default::default(),
        transform: None,
        view_slot: 0,
    });
    let mut out = Vec::new();
    gradient_gpu_instances_into(&list.gradient_instances, &mut out);
    let grid = UIPixelGrid {
        scale: [2.0; 2],
        offset: [0.0; 2],
    };
    crate::upload::gradients::snap_gradient_quads(&World::new(), &list, &[grid], &mut out);
    assert_eq!(out[0].position, [10.5, 20.5]);
    assert_eq!(out[0].size, [100.0, 59.5]);
    let mut expected = instance;
    expected.position = [10.5, 20.5];
    expected.size = [100.0, 59.5];
    let mut whole = Vec::new();
    gradient_gpu_instances_into(&[expected], &mut whole);
    assert_eq!(out[0].origin, whole[0].origin);
    assert_eq!(out[0].extent, whole[0].extent);
}

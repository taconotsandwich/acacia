use super::*;
use acacia_ui_api::UiImageSampler;

#[test]
fn new_draw_list_is_empty() {
    let list = UiDrawList::new();
    assert!(list.batches.is_empty());
    assert!(list.rect_instances.is_empty());
    assert!(list.text_instances.is_empty());
    assert!(list.shadow_instances.is_empty());
    assert!(list.image_instances.is_empty());
    assert!(list.gradient_instances.is_empty());
}

#[test]
fn clear_resets_draw_list() {
    let mut list = UiDrawList::new();
    list.batches.push(UiBatch {
        kind: BatchKind::Rect,
        instance_start: 0,
        instance_count: 1,
        clip: ClipId::ROOT,
        image_source: None,
        image_sampler: UiImageSampler::default(),
        transform: None,
        view_slot: 0,
    });
    list.rect_instances
        .push(UiRectInstance::solid([0.0, 0.0], [10.0, 10.0], [1.0; 4]));
    list.gradient_instances.push(gradient_quad(0));
    list.clear();
    assert!(list.batches.is_empty());
    assert!(list.rect_instances.is_empty());
    assert!(list.gradient_instances.is_empty());
}

fn gradient_quad(ramp_row: u32) -> crate::instance::UiGradientDrawInstance {
    crate::instance::UiGradientDrawInstance {
        position: [0.0, 0.0],
        size: [10.0, 10.0],
        corner_radii: [0.0; 4],
        color: [1.0; 4],
        geometry: crate::gradient::GradientGeometry::Linear {
            angle: acacia_ui_api::UiAngle::ZERO,
        },
        ramp_row,
    }
}

/// A gradient quad names its ramp by the row the store handed out, so the whole
/// frame's gradients read out of one texture whatever they are made of.
#[test]
fn a_gradient_quad_names_the_row_the_ramp_store_allocated() {
    use crate::gradient::{GradientStop, NormalizedGradient, UiGradientRamps};

    let stops = [
        GradientStop {
            color: [1.0, 0.0, 0.0, 1.0],
            position: None,
        },
        GradientStop {
            color: [0.0, 0.0, 1.0, 1.0],
            position: None,
        },
    ];
    let geometry = crate::gradient::GradientGeometry::Linear {
        angle: acacia_ui_api::UiAngle::ZERO,
    };
    let gradient = NormalizedGradient::normalize(geometry, &stops).expect("two stops normalize");
    let mut ramps = UiGradientRamps::new();

    let mut list = UiDrawList::new();
    list.gradient_instances.push(gradient_quad(ramps.row(&gradient)));

    assert_eq!(list.gradient_instances[0].ramp_row, 0);
    assert_eq!(list.gradient_instances[0].geometry, geometry);
    assert_eq!(ramps.len(), 1);
}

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
    list.gradient_instances.push(gradient_quad(0, 2));
    list.clear();
    assert!(list.batches.is_empty());
    assert!(list.rect_instances.is_empty());
    assert!(list.gradient_instances.is_empty());
    assert!(list.gradient_stops.is_empty());
}

fn gradient_quad(stop_start: u32, stop_count: u32) -> crate::instance::UiGradientDrawInstance {
    crate::instance::UiGradientDrawInstance {
        position: [0.0, 0.0],
        size: [10.0, 10.0],
        corner_radii: [0.0; 4],
        color: [1.0; 4],
        geometry: crate::gradient::GradientGeometry::Linear {
            angle: acacia_ui_api::UiAngle::ZERO,
        },
        stop_start,
        stop_count,
        repeating: false,
        color_space: crate::gradient::GradientColorSpace::Srgb,
    }
}

/// A gradient quad names its stop slice directly in the draw list's stop buffer.
#[test]
fn a_gradient_quad_names_its_stops_in_the_draw_list() {
    use crate::gradient::{GradientStop, NormalizedGradient};
    use crate::instance::UiGradientStopGpu;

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

    let mut list = UiDrawList::new();
    let stop_start = list.gradient_stops.len() as u32;
    list.gradient_stops
        .extend(gradient.stops().iter().copied().map(UiGradientStopGpu::from));
    list.gradient_instances
        .push(gradient_quad(stop_start, gradient.stops().len() as u32));

    assert_eq!(list.gradient_instances[0].stop_start, 0);
    assert_eq!(list.gradient_instances[0].stop_count, 2);
    assert_eq!(list.gradient_instances[0].geometry, geometry);
    assert_eq!(list.gradient_stops.len(), 2);
}

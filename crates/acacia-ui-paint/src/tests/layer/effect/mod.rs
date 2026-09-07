use super::*;
use crate::instance::UiImageSource;

/// The colour a folded transform leaves behind.
fn apply(transform: &UiColorTransform, color: [f32; 3]) -> [f32; 3] {
    let mut out = [0.0; 3];
    for (channel, value) in out.iter_mut().enumerate() {
        let row = transform[channel];
        *value = row[0] * color[0] + row[1] * color[1] + row[2] * color[2] + row[3];
    }
    out
}

fn close(left: [f32; 3], right: [f32; 3]) -> bool {
    left.iter()
        .zip(right.iter())
        .all(|(l, r)| (l - r).abs() < 1e-4)
}

fn filtered(ops: Vec<UiFilterOp>) -> UiLayerComposite {
    let passes = UiFilterPass::ordered(&ops);
    let UiFilterPass::Color(color) = &passes[0] else {
        panic!("expected color pass")
    };
    color.clone()
}

const COLOR: [f32; 3] = [0.25, 0.5, 0.75];

#[test]
fn an_unfiltered_layer_is_composited_exactly_as_it_was_drawn() {
    let folded = UiLayerComposite::of(&UiLayerEffect::None);
    assert!(close(apply(&folded.color, COLOR), COLOR));
    assert_eq!(folded.alpha, 1.0);
    assert_eq!(folded.mask_mode(), 0.0);
}

#[test]
fn a_mask_reaches_the_composite_with_the_mode_it_is_read_by() {
    let source = UiImageSource::Asset("mask.png".to_string());
    let alpha = UiLayerComposite::of(&UiLayerEffect::Mask {
        source: source.clone(),
        mode: UiMaskMode::Alpha,
    });
    let luminance = UiLayerComposite::of(&UiLayerEffect::Mask {
        source: source.clone(),
        mode: UiMaskMode::Luminance,
    });
    assert_eq!(alpha.mask, Some((source.clone(), UiMaskMode::Alpha)));
    assert_eq!(alpha.mask_mode(), 1.0);
    assert_eq!(luminance.mask_mode(), 2.0);
    // A mask changes nothing about the colour it covers.
    assert!(close(apply(&alpha.color, COLOR), COLOR));
}

#[test]
fn brightness_scales_every_channel_by_the_amount() {
    let folded = filtered(vec![UiFilterOp::Brightness(2.0)]);
    assert!(close(apply(&folded.color, COLOR), [0.5, 1.0, 1.5]));
}

#[test]
fn contrast_leaves_mid_grey_where_it_is() {
    let folded = filtered(vec![UiFilterOp::Contrast(3.0)]);
    assert!(close(
        apply(&folded.color, [0.5, 0.5, 0.5]),
        [0.5, 0.5, 0.5]
    ));
    // Three times the distance from grey, in both directions.
    assert!(close(
        apply(&folded.color, [0.6, 0.4, 0.5]),
        [0.8, 0.2, 0.5]
    ));
}

#[test]
fn full_grayscale_leaves_the_colours_own_luminance_in_every_channel() {
    let folded = filtered(vec![UiFilterOp::Grayscale(1.0)]);
    let luma = 0.2126 * COLOR[0] + 0.7152 * COLOR[1] + 0.0722 * COLOR[2];
    assert!(close(apply(&folded.color, COLOR), [luma, luma, luma]));
}

#[test]
fn draining_the_colour_and_turning_saturation_down_are_the_same_map() {
    let drained = filtered(vec![UiFilterOp::Grayscale(0.3)]);
    let turned = filtered(vec![UiFilterOp::Saturate(0.7)]);
    assert!(close(
        apply(&drained.color, COLOR),
        apply(&turned.color, COLOR)
    ));
}

#[test]
fn opacity_is_kept_out_of_the_colour() {
    let folded = filtered(vec![UiFilterOp::Opacity(0.25)]);
    assert_eq!(folded.alpha, 0.25);
    assert!(close(apply(&folded.color, COLOR), COLOR));
}

#[test]
fn color_passes_clamp_before_the_next_operation() {
    let mut value = [1.0; 3];
    let passes = UiFilterPass::ordered(&[UiFilterOp::Brightness(2.0), UiFilterOp::Brightness(0.5)]);
    for pass in passes {
        let UiFilterPass::Color(color) = pass else {
            panic!("expected color")
        };
        value = apply(&color.color, value).map(|value| value.clamp(0.0, 1.0));
    }
    assert!(close(value, [0.5; 3]));
}

#[test]
fn blurs_keep_their_place_between_color_operations() {
    let passes = UiFilterPass::ordered(&[
        UiFilterOp::Brightness(2.0),
        UiFilterOp::Blur(3.0),
        UiFilterOp::Contrast(0.5),
        UiFilterOp::Blur(4.0),
    ]);
    assert_eq!(passes.len(), 6);
    assert!(matches!(passes[0], UiFilterPass::Color(_)));
    assert_eq!(
        passes[1],
        UiFilterPass::Blur {
            axis: UiBlurAxis::Across,
            sigma: 3.0
        }
    );
    assert_eq!(
        passes[2],
        UiFilterPass::Blur {
            axis: UiBlurAxis::Down,
            sigma: 3.0
        }
    );
    assert!(matches!(passes[3], UiFilterPass::Color(_)));
    assert_eq!(
        passes[4],
        UiFilterPass::Blur {
            axis: UiBlurAxis::Across,
            sigma: 4.0
        }
    );
    assert_eq!(
        passes[5],
        UiFilterPass::Blur {
            axis: UiBlurAxis::Down,
            sigma: 4.0
        }
    );
}

#[test]
fn a_nonpositive_blur_needs_no_pass() {
    assert!(UiFilterPass::ordered(&[UiFilterOp::Blur(-2.0), UiFilterOp::Blur(0.0)]).is_empty());
}

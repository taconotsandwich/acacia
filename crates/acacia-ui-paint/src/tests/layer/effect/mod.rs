use super::*;
use crate::instance::UiImageSource;
use crate::layer::UiMaskSource;
use acacia_ui_api::UiBlendMode;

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
    left.iter().zip(right.iter()).all(|(l, r)| (l - r).abs() < 1e-4)
}

fn mask(mode: UiMaskMode) -> UiEffect {
    UiEffect::Mask {
        source: UiMaskSource::Image(UiImageSource::Asset("mask.png".to_string())),
        mode,
    }
}

const COLOR: [f32; 3] = [0.25, 0.5, 0.75];

#[test]
fn an_unfiltered_layer_is_composited_exactly_as_it_was_drawn() {
    let (passes, folded) = UiEffectPass::ordered(&[]);
    assert!(passes.is_empty());
    assert!(close(apply(&folded.color, COLOR), COLOR));
    assert_eq!(folded.alpha, 1.0);
    assert_eq!(folded.mask_mode(), 0.0);
}

#[test]
fn a_mask_reaches_the_composite_with_the_mode_it_is_read_by() {
    let source = UiMaskSource::Image(UiImageSource::Asset("mask.png".to_string()));
    let (_, alpha) = UiEffectPass::ordered(&[mask(UiMaskMode::Alpha)]);
    let (_, luminance) = UiEffectPass::ordered(&[mask(UiMaskMode::Luminance)]);
    assert_eq!(alpha.mask, Some((source.clone(), UiMaskMode::Alpha)));
    assert_eq!(alpha.mask_mode(), 1.0);
    assert_eq!(luminance.mask_mode(), 2.0);
    // A mask changes nothing about the colour it covers.
    assert!(close(apply(&alpha.color, COLOR), COLOR));
}

#[test]
fn brightness_scales_every_channel_by_the_amount() {
    let folded = UiColorMatrix::brightness(2.0);
    assert!(close(apply(&folded.color, COLOR), [0.5, 1.0, 1.5]));
}

#[test]
fn contrast_leaves_mid_grey_where_it_is() {
    let folded = UiColorMatrix::contrast(3.0);
    assert!(close(apply(&folded.color, [0.5, 0.5, 0.5]), [0.5, 0.5, 0.5]));
    // Three times the distance from grey, in both directions.
    assert!(close(apply(&folded.color, [0.6, 0.4, 0.5]), [0.8, 0.2, 0.5]));
}

#[test]
fn full_grayscale_leaves_the_colours_own_luminance_in_every_channel() {
    let folded = UiColorMatrix::grayscale(1.0);
    let luma = 0.2126 * COLOR[0] + 0.7152 * COLOR[1] + 0.0722 * COLOR[2];
    assert!(close(apply(&folded.color, COLOR), [luma, luma, luma]));
}

#[test]
fn draining_the_colour_and_turning_saturation_down_are_the_same_map() {
    let drained = UiColorMatrix::grayscale(0.3);
    let turned = UiColorMatrix::saturate(0.7);
    assert!(close(apply(&drained.color, COLOR), apply(&turned.color, COLOR)));
}

#[test]
fn opacity_is_kept_out_of_the_colour() {
    let folded = UiColorMatrix::opacity(0.25);
    assert_eq!(folded.alpha, 0.25);
    assert!(close(apply(&folded.color, COLOR), COLOR));
}

#[test]
fn color_passes_clamp_before_the_next_operation() {
    let mut value = [1.0; 3];
    let chain = [
        UiEffect::ColorMatrix(UiColorMatrix::brightness(2.0)),
        UiEffect::ColorMatrix(UiColorMatrix::brightness(0.5)),
    ];
    let (passes, composite) = UiEffectPass::ordered(&chain);
    assert_eq!(passes.len(), 1, "the second step is the composite");
    for pass in passes {
        let UiEffectPass::Color(color) = pass else {
            panic!("expected color")
        };
        value = apply(&color.color, value).map(|value| value.clamp(0.0, 1.0));
    }
    value = apply(&composite.color, value).map(|value| value.clamp(0.0, 1.0));
    assert!(close(value, [0.5; 3]));
}

#[test]
fn blurs_keep_their_place_between_color_operations() {
    let (passes, composite) = UiEffectPass::ordered(&[
        UiEffect::ColorMatrix(UiColorMatrix::brightness(2.0)),
        UiEffect::Blur(3.0),
        UiEffect::ColorMatrix(UiColorMatrix::contrast(0.5)),
        UiEffect::Blur(4.0),
    ]);
    assert_eq!(composite, UiLayerComposite::default());
    assert_eq!(passes.len(), 6);
    assert!(matches!(passes[0], UiEffectPass::Color(_)));
    assert_eq!(
        passes[1],
        UiEffectPass::Blur {
            axis: UiBlurAxis::Across,
            sigma: 3.0
        }
    );
    assert_eq!(
        passes[2],
        UiEffectPass::Blur {
            axis: UiBlurAxis::Down,
            sigma: 3.0
        }
    );
    assert!(matches!(passes[3], UiEffectPass::Color(_)));
    assert_eq!(
        passes[4],
        UiEffectPass::Blur {
            axis: UiBlurAxis::Across,
            sigma: 4.0
        }
    );
    assert_eq!(
        passes[5],
        UiEffectPass::Blur {
            axis: UiBlurAxis::Down,
            sigma: 4.0
        }
    );
}

#[test]
fn a_nonpositive_blur_needs_no_pass() {
    let (passes, _) = UiEffectPass::ordered(&[UiEffect::Blur(-2.0), UiEffect::Blur(0.0)]);
    assert!(passes.is_empty());
}

/// A mask that something later in the chain reads runs as a pass of its own,
/// in its place, and the composite is left with nothing to do.
#[test]
fn a_mask_keeps_its_place_in_the_chain() {
    let (passes, composite) = UiEffectPass::ordered(&[mask(UiMaskMode::Luminance), UiEffect::Blur(2.0)]);
    assert_eq!(passes.len(), 3);
    assert!(matches!(&passes[0], UiEffectPass::Color(color) if color.mask_mode() == 2.0));
    assert_eq!(composite, UiLayerComposite::default());
}

/// A backdrop says where the chain starts, so it runs no pass of its own.
#[test]
fn a_backdrop_runs_no_pass() {
    let (passes, composite) =
        UiEffectPass::ordered(&[UiEffect::Backdrop, UiEffect::ColorMatrix(UiColorMatrix::opacity(0.5))]);
    assert!(passes.is_empty());
    assert_eq!(composite.alpha, 0.5);
}

fn shadow(deviation: f32) -> UiEffect {
    UiEffect::DropShadow {
        offset: [2.0, -3.0],
        deviation,
        color: [1.0, 0.0, 0.0, 0.5],
    }
}

/// A drop shadow is the two halves of its blur and one pass that lays the
/// blurred coverage beneath the stage the blur started from.
#[test]
fn a_drop_shadow_blurs_and_then_reads_back_past_its_blur() {
    let (passes, composite) =
        UiEffectPass::ordered(&[UiEffect::ColorMatrix(UiColorMatrix::brightness(2.0)), shadow(4.0)]);
    assert_eq!(composite, UiLayerComposite::default());
    assert_eq!(passes.len(), 4);
    assert!(matches!(passes[0], UiEffectPass::Color(_)));
    assert_eq!(
        passes[1],
        UiEffectPass::Blur {
            axis: UiBlurAxis::Across,
            sigma: 4.0
        }
    );
    assert_eq!(
        passes[2],
        UiEffectPass::Blur {
            axis: UiBlurAxis::Down,
            sigma: 4.0
        }
    );
    assert_eq!(
        passes[3],
        UiEffectPass::Shadow {
            offset: [2.0, -3.0],
            color: [1.0, 0.0, 0.0, 0.5],
            source: 1,
        },
        "the shadow lands beneath stage 1, what the brightness pass wrote"
    );
}

/// A sharp shadow needs no blur, so its one pass reads a single stage twice.
#[test]
fn a_sharp_drop_shadow_is_one_pass() {
    let (passes, _) = UiEffectPass::ordered(&[shadow(0.0)]);
    assert_eq!(
        passes,
        [UiEffectPass::Shadow {
            offset: [2.0, -3.0],
            color: [1.0, 0.0, 0.0, 0.5],
            source: 0,
        }]
    );
    assert_eq!(shadow(0.0).image_source(), None);
}

/// A colour step after a shadow is applied to the shadow and what it lies
/// beneath alike, by the composite.
#[test]
fn a_colour_step_after_a_drop_shadow_is_the_composite() {
    let (passes, composite) = UiEffectPass::ordered(&[shadow(1.0), UiEffect::ColorMatrix(UiColorMatrix::opacity(0.5))]);
    assert_eq!(passes.len(), 3);
    assert!(matches!(passes[2], UiEffectPass::Shadow { source: 0, .. }));
    assert_eq!(composite.alpha, 0.5);
}

/// A blend is how the composite lays the chain's result down, not a pass over
/// it, so it costs no pass wherever it is listed.
#[test]
fn a_blend_is_the_composite_and_runs_no_pass() {
    let (passes, composite) = UiEffectPass::ordered(&[
        UiEffect::Blend(UiBlendMode::Screen),
        UiEffect::ColorMatrix(UiColorMatrix::opacity(0.5)),
    ]);
    assert!(passes.is_empty());
    assert_eq!(composite.blend, UiBlendMode::Screen);
    assert_eq!(composite.alpha, 0.5, "the colour step still folds into it");
}

/// The backdrop a blend reads is bound where a mask would be, so a mask on a
/// layer blended that way runs as a pass of its own; a blend the GPU computes
/// reads nothing and leaves the mask in the composite.
#[test]
fn a_mask_runs_as_a_pass_only_beside_a_blend_that_reads_its_backdrop() {
    let chain = |mode| [mask(UiMaskMode::Alpha), UiEffect::Blend(mode)];
    let (passes, composite) = UiEffectPass::ordered(&chain(UiBlendMode::Difference));
    assert!(matches!(&passes[..], [UiEffectPass::Color(step)] if step.mask.is_some()));
    assert!(composite.mask.is_none());
    assert_eq!(composite.blend, UiBlendMode::Difference);

    let (passes, composite) = UiEffectPass::ordered(&chain(UiBlendMode::Multiply));
    assert!(passes.is_empty());
    assert_eq!(composite.mask_mode(), 1.0);
}

/// Five modes are one blend state each; every other one is computed in the
/// shader from a copy of the backdrop.
#[test]
fn only_the_modes_no_blend_state_expresses_read_the_backdrop() {
    use UiBlendMode::*;
    let fixed = [Normal, Multiply, Screen, Darken, Lighten, PlusLighter];
    let read = [
        Overlay, ColorDodge, ColorBurn, HardLight, SoftLight, Difference, Exclusion, Hue, Saturation, Color, Luminosity,
    ];
    assert!(fixed.iter().all(|mode| !mode.reads_backdrop()));
    assert!(read.iter().all(|mode| mode.reads_backdrop()));
}

/// The composite shader knows each mode by the number it is listed at in the
/// compositing specification, `plus-lighter` last.
#[test]
fn a_blend_reaches_the_shader_by_its_place_in_the_specification() {
    assert_eq!(UiBlendMode::Normal.shader_code(), 0.0);
    assert_eq!(UiBlendMode::Overlay.shader_code(), 3.0);
    assert_eq!(UiBlendMode::Darken.shader_code(), 4.0);
    assert_eq!(UiBlendMode::Luminosity.shader_code(), 15.0);
    assert_eq!(UiBlendMode::PlusLighter.shader_code(), 16.0);
}

#[test]
fn shader_pass_keeps_order_before_filters_and_is_not_folded() {
    let spec = UiShaderEffect {
        material: UiMaterialRef::Key("fx.mat".to_string()),
        element_rect: [10.0, 20.0, 64.0, 32.0],
        opacity: 0.75,
        properties: vec![("mix".to_string(), acacia_value::Value::Float(0.5))],
    };
    let (passes, composite) = UiEffectPass::ordered(&[
        UiEffect::Shader(spec.clone()),
        UiEffect::ColorMatrix(UiColorMatrix::opacity(0.5)),
        UiEffect::Blend(UiBlendMode::Multiply),
    ]);
    assert_eq!(passes, vec![UiEffectPass::Shader(spec)]);
    assert_eq!(composite.alpha, 0.5);
    assert_eq!(composite.blend, UiBlendMode::Multiply);
}

#[test]
fn sepia_invert_and_hue_rotate_follow_css_filter_matrices() {
    let sepia_id = UiColorMatrix::sepia(0.0);
    assert!(close(apply(&sepia_id.color, COLOR), COLOR));
    let sepia_full = UiColorMatrix::sepia(1.0);
    assert!(close(apply(&sepia_full.color, [1.0, 0.0, 0.0]), [0.393, 0.349, 0.272]));

    let invert_half = UiColorMatrix::invert(0.5);
    assert!(close(apply(&invert_half.color, COLOR), [0.5, 0.5, 0.5]));
    let invert_full = UiColorMatrix::invert(1.0);
    assert!(close(apply(&invert_full.color, COLOR), [0.75, 0.5, 0.25]));

    let hue_zero = UiColorMatrix::hue_rotate(0.0);
    assert!(close(apply(&hue_zero.color, COLOR), COLOR));
    let hue_turn = UiColorMatrix::hue_rotate(std::f32::consts::TAU);
    assert!(close(apply(&hue_turn.color, COLOR), COLOR));
    let hue_120 = UiColorMatrix::hue_rotate((120.0_f32).to_radians());
    let rotated = apply(&hue_120.color, [1.0, 0.0, 0.0]);
    assert!(rotated[1] > rotated[0] && rotated[1] > rotated[2], "{rotated:?}");
}

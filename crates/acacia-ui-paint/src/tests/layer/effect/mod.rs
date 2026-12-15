use super::*;
use crate::instance::UIImageSource;
use crate::layer::UIMaskSource;
use acacia_ui_api::UiBlendMode;

/// The colour a folded transform leaves behind.
fn apply(transform: &UIColorTransform, color: [f32; 3]) -> [f32; 3] {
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

fn mask(mode: UIMaskMode) -> UIEffect {
    UIEffect::Mask {
        source: UIMaskSource::Image(UIImageSource::Asset("mask.png".to_string())),
        mode,
    }
}

const COLOR: [f32; 3] = [0.25, 0.5, 0.75];

#[test]
fn an_unfiltered_layer_is_composited_exactly_as_it_was_drawn() {
    let (passes, folded) = UIEffectPass::ordered(&[]);
    assert!(passes.is_empty());
    assert!(close(apply(&folded.color, COLOR), COLOR));
    assert_eq!(folded.alpha, 1.0);
    assert_eq!(folded.mask_mode(), 0.0);
}

#[test]
fn a_mask_reaches_the_composite_with_the_mode_it_is_read_by() {
    let source = UIMaskSource::Image(UIImageSource::Asset("mask.png".to_string()));
    let (_, alpha) = UIEffectPass::ordered(&[mask(UIMaskMode::Alpha)]);
    let (_, luminance) = UIEffectPass::ordered(&[mask(UIMaskMode::Luminance)]);
    assert_eq!(alpha.mask, Some((source.clone(), UIMaskMode::Alpha)));
    assert_eq!(alpha.mask_mode(), 1.0);
    assert_eq!(luminance.mask_mode(), 2.0);
    // A mask changes nothing about the colour it covers.
    assert!(close(apply(&alpha.color, COLOR), COLOR));
}

#[test]
fn brightness_scales_every_channel_by_the_amount() {
    let folded = UIColorMatrix::brightness(2.0);
    assert!(close(apply(&folded.color, COLOR), [0.5, 1.0, 1.5]));
}

#[test]
fn contrast_leaves_mid_grey_where_it_is() {
    let folded = UIColorMatrix::contrast(3.0);
    assert!(close(apply(&folded.color, [0.5, 0.5, 0.5]), [0.5, 0.5, 0.5]));
    // Three times the distance from grey, in both directions.
    assert!(close(apply(&folded.color, [0.6, 0.4, 0.5]), [0.8, 0.2, 0.5]));
}

#[test]
fn full_grayscale_leaves_the_colours_own_luminance_in_every_channel() {
    let folded = UIColorMatrix::grayscale(1.0);
    let luma = 0.2126 * COLOR[0] + 0.7152 * COLOR[1] + 0.0722 * COLOR[2];
    assert!(close(apply(&folded.color, COLOR), [luma, luma, luma]));
}

#[test]
fn draining_the_colour_and_turning_saturation_down_are_the_same_map() {
    let drained = UIColorMatrix::grayscale(0.3);
    let turned = UIColorMatrix::saturate(0.7);
    assert!(close(apply(&drained.color, COLOR), apply(&turned.color, COLOR)));
}

#[test]
fn opacity_is_kept_out_of_the_colour() {
    let folded = UIColorMatrix::opacity(0.25);
    assert_eq!(folded.alpha, 0.25);
    assert!(close(apply(&folded.color, COLOR), COLOR));
}

#[test]
fn color_passes_clamp_before_the_next_operation() {
    let mut value = [1.0; 3];
    let chain = [
        UIEffect::ColorMatrix(UIColorMatrix::brightness(2.0)),
        UIEffect::ColorMatrix(UIColorMatrix::brightness(0.5)),
    ];
    let (passes, composite) = UIEffectPass::ordered(&chain);
    assert_eq!(passes.len(), 1, "the second step is the composite");
    for pass in passes {
        let UIEffectPass::Color(color) = pass else {
            panic!("expected color")
        };
        value = apply(&color.color, value).map(|value| value.clamp(0.0, 1.0));
    }
    value = apply(&composite.color, value).map(|value| value.clamp(0.0, 1.0));
    assert!(close(value, [0.5; 3]));
}

#[test]
fn blurs_keep_their_place_between_color_operations() {
    let (passes, composite) = UIEffectPass::ordered(&[
        UIEffect::ColorMatrix(UIColorMatrix::brightness(2.0)),
        UIEffect::Blur(3.0),
        UIEffect::ColorMatrix(UIColorMatrix::contrast(0.5)),
        UIEffect::Blur(4.0),
    ]);
    assert_eq!(composite, UILayerComposite::default());
    assert_eq!(passes.len(), 6);
    assert!(matches!(passes[0], UIEffectPass::Color(_)));
    assert_eq!(
        passes[1],
        UIEffectPass::Blur {
            axis: UIBlurAxis::Across,
            sigma: 3.0
        }
    );
    assert_eq!(
        passes[2],
        UIEffectPass::Blur {
            axis: UIBlurAxis::Down,
            sigma: 3.0
        }
    );
    assert!(matches!(passes[3], UIEffectPass::Color(_)));
    assert_eq!(
        passes[4],
        UIEffectPass::Blur {
            axis: UIBlurAxis::Across,
            sigma: 4.0
        }
    );
    assert_eq!(
        passes[5],
        UIEffectPass::Blur {
            axis: UIBlurAxis::Down,
            sigma: 4.0
        }
    );
}

#[test]
fn a_nonpositive_blur_needs_no_pass() {
    let (passes, _) = UIEffectPass::ordered(&[UIEffect::Blur(-2.0), UIEffect::Blur(0.0)]);
    assert!(passes.is_empty());
}

/// A mask that something later in the chain reads runs as a pass of its own,
/// in its place, and the composite is left with nothing to do.
#[test]
fn a_mask_keeps_its_place_in_the_chain() {
    let (passes, composite) = UIEffectPass::ordered(&[mask(UIMaskMode::Luminance), UIEffect::Blur(2.0)]);
    assert_eq!(passes.len(), 3);
    assert!(matches!(&passes[0], UIEffectPass::Color(color) if color.mask_mode() == 2.0));
    assert_eq!(composite, UILayerComposite::default());
}

/// A backdrop says where the chain starts, so it runs no pass of its own.
#[test]
fn a_backdrop_runs_no_pass() {
    let (passes, composite) =
        UIEffectPass::ordered(&[UIEffect::Backdrop, UIEffect::ColorMatrix(UIColorMatrix::opacity(0.5))]);
    assert!(passes.is_empty());
    assert_eq!(composite.alpha, 0.5);
}

fn shadow(deviation: f32) -> UIEffect {
    UIEffect::DropShadow {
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
        UIEffectPass::ordered(&[UIEffect::ColorMatrix(UIColorMatrix::brightness(2.0)), shadow(4.0)]);
    assert_eq!(composite, UILayerComposite::default());
    assert_eq!(passes.len(), 4);
    assert!(matches!(passes[0], UIEffectPass::Color(_)));
    assert_eq!(
        passes[1],
        UIEffectPass::Blur {
            axis: UIBlurAxis::Across,
            sigma: 4.0
        }
    );
    assert_eq!(
        passes[2],
        UIEffectPass::Blur {
            axis: UIBlurAxis::Down,
            sigma: 4.0
        }
    );
    assert_eq!(
        passes[3],
        UIEffectPass::Shadow {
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
    let (passes, _) = UIEffectPass::ordered(&[shadow(0.0)]);
    assert_eq!(
        passes,
        [UIEffectPass::Shadow {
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
    let (passes, composite) = UIEffectPass::ordered(&[shadow(1.0), UIEffect::ColorMatrix(UIColorMatrix::opacity(0.5))]);
    assert_eq!(passes.len(), 3);
    assert!(matches!(passes[2], UIEffectPass::Shadow { source: 0, .. }));
    assert_eq!(composite.alpha, 0.5);
}

/// A blend is how the composite lays the chain's result down, not a pass over
/// it, so it costs no pass wherever it is listed.
#[test]
fn a_blend_is_the_composite_and_runs_no_pass() {
    let (passes, composite) = UIEffectPass::ordered(&[
        UIEffect::Blend(UiBlendMode::Screen),
        UIEffect::ColorMatrix(UIColorMatrix::opacity(0.5)),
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
    let chain = |mode| [mask(UIMaskMode::Alpha), UIEffect::Blend(mode)];
    let (passes, composite) = UIEffectPass::ordered(&chain(UiBlendMode::Difference));
    assert!(matches!(&passes[..], [UIEffectPass::Color(step)] if step.mask.is_some()));
    assert!(composite.mask.is_none());
    assert_eq!(composite.blend, UiBlendMode::Difference);

    let (passes, composite) = UIEffectPass::ordered(&chain(UiBlendMode::Multiply));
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
    let spec = UIShaderEffect {
        material: UIMaterialRef::Key("fx.mat".to_string()),
        element_rect: [10.0, 20.0, 64.0, 32.0],
        opacity: 0.75,
        properties: vec![("mix".to_string(), acacia_value::Value::Float(0.5))],
    };
    let (passes, composite) = UIEffectPass::ordered(&[
        UIEffect::Shader(spec.clone()),
        UIEffect::ColorMatrix(UIColorMatrix::opacity(0.5)),
        UIEffect::Blend(UiBlendMode::Multiply),
    ]);
    assert_eq!(passes, vec![UIEffectPass::Shader(spec)]);
    assert_eq!(composite.alpha, 0.5);
    assert_eq!(composite.blend, UiBlendMode::Multiply);
}

#[test]
fn sepia_invert_and_hue_rotate_follow_css_filter_matrices() {
    let sepia_id = UIColorMatrix::sepia(0.0);
    assert!(close(apply(&sepia_id.color, COLOR), COLOR));
    let sepia_full = UIColorMatrix::sepia(1.0);
    assert!(close(apply(&sepia_full.color, [1.0, 0.0, 0.0]), [0.393, 0.349, 0.272]));

    let invert_half = UIColorMatrix::invert(0.5);
    assert!(close(apply(&invert_half.color, COLOR), [0.5, 0.5, 0.5]));
    let invert_full = UIColorMatrix::invert(1.0);
    assert!(close(apply(&invert_full.color, COLOR), [0.75, 0.5, 0.25]));

    let hue_zero = UIColorMatrix::hue_rotate(0.0);
    assert!(close(apply(&hue_zero.color, COLOR), COLOR));
    let hue_turn = UIColorMatrix::hue_rotate(std::f32::consts::TAU);
    assert!(close(apply(&hue_turn.color, COLOR), COLOR));
    let hue_120 = UIColorMatrix::hue_rotate((120.0_f32).to_radians());
    let rotated = apply(&hue_120.color, [1.0, 0.0, 0.0]);
    assert!(rotated[1] > rotated[0] && rotated[1] > rotated[2], "{rotated:?}");
}

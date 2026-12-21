use super::*;

#[cfg(feature = "shader-authoring")]
#[test]
fn all_shared_filter_shaders_validate_with_naga() {
    use crate::shader_registry::{COLOR_MATRIX_VARIANTS, SEPARABLE_BLUR_VARIANTS, SHADOW_VARIANTS};
    for set in [SEPARABLE_BLUR_VARIANTS, COLOR_MATRIX_VARIANTS, SHADOW_VARIANTS] {
        let composed = acacia_shader::validate_variant_set(&set)
            .unwrap_or_else(|err| panic!("shared filter `{}` failed validation:\n{err}", set.name));
        assert_eq!(composed.len(), 1);
    }
}

#[test]
fn a_separable_blur_pass_reads_its_source_and_draws_its_target() {
    let format = acacia_rhi::TextureFormat::Rgba16Float;
    let mut graph = crate::graph::RhiRenderGraph::new(64, 32);
    graph.add_pass("draw", |b| {
        b.write_color("scene", format);
    });
    add_separable_blur_pass(
        &mut graph,
        "blur_horizontal",
        "scene",
        FilterTarget::Color {
            name: "blurred".to_string(),
            format,
        },
        None,
        SeparableBlurSpec::bloom(BlurAxis::Horizontal, (64, 32), 1, 1.0),
        FilterUniformSlot::new("blur_test"),
    );

    let scene = graph.resource_id("scene").unwrap();
    let blurred = graph.resource_id("blurred").expect("the blur declares its target");
    let pass = graph.pass(1).expect("the blur adds one pass");
    assert_eq!(graph.pass_count(), 2);
    assert_eq!(pass.name(), "blur_horizontal");
    assert_eq!(pass.all_reads().collect::<Vec<_>>(), [scene]);
    assert_eq!(pass.all_writes().collect::<Vec<_>>(), [blurred]);
}

#[test]
fn a_color_matrix_pass_reads_its_inputs_and_declares_its_target() {
    let format = acacia_rhi::TextureFormat::Rgba16Float;
    let mut graph = crate::graph::RhiRenderGraph::new(64, 32);
    graph.add_pass("draw", |b| {
        b.write_color("scene", format);
        b.write_color("mask", acacia_rhi::TextureFormat::R8Unorm);
    });
    add_color_matrix_pass(
        &mut graph,
        "color_grade",
        "scene",
        FilterTarget::ColorMatching {
            name: "graded".to_string(),
            format,
            matching: "scene".to_string(),
        },
        Some(FilterMaskResource {
            name: "mask".to_string(),
            uv_bounds: [0.0, 0.0, 1.0, 1.0],
            mode: FilterMaskMode::Alpha,
        }),
        ColorMatrixSpec::color_grading(0.0, 0.0, 0.0, 1.0, 1.0),
        FilterUniformSlot::new("color_matrix_test"),
    );

    let scene = graph.resource_id("scene").unwrap();
    let mask = graph.resource_id("mask").unwrap();
    let graded = graph.resource_id("graded").expect("color matrix declares its target");
    let pass = graph.pass(1).expect("color matrix adds one pass");
    assert_eq!(graph.pass_count(), 2);
    assert_eq!(pass.name(), "color_grade");
    assert_eq!(pass.all_reads().collect::<Vec<_>>(), [scene, mask]);
    assert_eq!(pass.all_writes().collect::<Vec<_>>(), [graded]);
}

#[test]
fn a_shadow_pass_reads_above_shadow_and_mask_and_declares_its_target() {
    let format = acacia_rhi::TextureFormat::Rgba8Unorm;
    let mut graph = crate::graph::RhiRenderGraph::new(64, 32);
    graph.add_pass("draw", |b| {
        b.write_color("above", format);
        b.write_color("shadow", format);
        b.write_color("mask", acacia_rhi::TextureFormat::R8Unorm);
    });
    add_shadow_pass(
        &mut graph,
        "drop_shadow",
        "above",
        "shadow",
        FilterTarget::Color {
            name: "composited".to_string(),
            format,
        },
        Some(FilterMaskResource {
            name: "mask".to_string(),
            uv_bounds: [0.0, 0.0, 1.0, 1.0],
            mode: FilterMaskMode::Alpha,
        }),
        ShadowSpec::ui_layer((64, 32), (64, 32), [4.0, 4.0], [0.0, 0.0, 0.0, 0.5]),
        FilterUniformSlot::new("shadow_test"),
    );

    let above = graph.resource_id("above").unwrap();
    let shadow = graph.resource_id("shadow").unwrap();
    let mask = graph.resource_id("mask").unwrap();
    let composited = graph.resource_id("composited").expect("shadow declares its target");
    let pass = graph.pass(1).expect("shadow adds one pass");
    assert_eq!(graph.pass_count(), 2);
    assert_eq!(pass.name(), "drop_shadow");
    assert_eq!(pass.all_reads().collect::<Vec<_>>(), [above, shadow, mask]);
    assert_eq!(pass.all_writes().collect::<Vec<_>>(), [composited]);
}

#[test]
fn separable_blur_spec_preserves_ui_spacing_and_bloom_mapping() {
    let ui_h = SeparableBlurSpec::ui_layer(BlurAxis::Horizontal, (40, 30), (64, 64), 3.0)
        .to_uniform([0.0, 0.0, 1.0, 1.0], FilterMaskMode::None);
    assert_eq!(ui_h.source_uv, [0.0, 0.0, 40.0 / 64.0, 30.0 / 64.0]);
    assert_eq!(ui_h.target_uv, ui_h.source_uv);
    assert_eq!(ui_h.flags[0], 1.0);
    assert_eq!(ui_h.flags[2], 0.0);
    assert!(ui_h.blur[0] > 0.0 && ui_h.blur[1] == 0.0);
    assert_eq!(ui_h.blur[3], 9.0);

    let wide = SeparableBlurSpec::ui_layer(BlurAxis::Vertical, (300, 200), (512, 256), 100.0)
        .to_uniform([0.0, 0.0, 1.0, 1.0], FilterMaskMode::None);
    assert!(wide.blur[3] <= MAX_SEPARABLE_BLUR_TAPS);
    assert!(wide.blur[1] > 1.0 / 256.0);

    let bloom = SeparableBlurSpec::bloom(BlurAxis::Horizontal, (960, 540), 4, 1.0)
        .to_uniform([0.0, 0.0, 1.0, 1.0], FilterMaskMode::None);
    assert_eq!(bloom.flags[0], 0.0);
    assert_eq!(bloom.flags[2], 1.0);
    assert!((bloom.blur[2] - 1.75).abs() < 1e-4);
}

#[test]
fn color_grading_matrix_matches_exposure_temperature_tint_and_contrast() {
    let spec = ColorMatrixSpec::color_grading(1.0, 0.5, -0.5, 1.5, 1.2);
    assert_eq!(spec.alpha_mode, ColorMatrixAlphaMode::HdrStraight);
    let uniform = spec.to_uniform([0.0, 0.0, 1.0, 1.0], FilterMaskMode::None);
    assert_eq!(uniform.controls[3], 1.0);
    assert_eq!(uniform.controls[1], 1.2);
    let bias = 0.18 * (1.0 - 1.5);
    assert!((uniform.color_r[0] - 2.0 * 1.06 * 1.5).abs() < 1e-5);
    assert!((uniform.color_g[1] - 2.0 * 0.96 * 1.5).abs() < 1e-5);
    assert!((uniform.color_b[2] - 2.0 * 0.94 * 1.5).abs() < 1e-5);
    assert!((uniform.color_r[3] - bias).abs() < 1e-6);
}

#[test]
fn filter_region_pixel_rect_and_shadow_premultiply_are_consistent() {
    let region = FilterRegion::pixel_rect([10, 20, 30, 40], [100, 200], [0.25, 0.5, 0.75, 1.0]);
    assert_eq!(region.target_uv, [0.1, 0.1, 0.4, 0.3]);
    assert_eq!(region.scissor, Some([10, 20, 30, 40]));

    let shadow = ShadowSpec::ui_layer((64, 64), (128, 64), [8.0, -4.0], [1.0, 0.5, 0.25, 0.5]);
    let uniform = shadow.to_uniform([0.0, 0.0, 1.0, 1.0], FilterMaskMode::Alpha);
    assert_eq!(uniform.color, [0.5, 0.25, 0.125, 0.5]);
    assert_eq!(uniform.controls, [8.0 / 128.0, -4.0 / 64.0, 1.0, 0.0]);
}

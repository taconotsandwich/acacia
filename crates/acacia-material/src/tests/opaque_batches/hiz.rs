use glam::Mat4;

use crate::opaque_batches::builder::build_opaque_batch_plan;
use crate::opaque_batches::compact::{CULL_MODE_PHASE2_LIST, compact_params_for_phase2};
use crate::opaque_batches::hiz_cull::{hiz_phase1_params, hiz_phase2_params};
use crate::opaque_batches::hiz_history::{
    DEFAULT_HIZ_MAX_MIPS, HiZPyramidLayout, gbuffer_batch_limit, history_matches_layout, hiz_batch_limit_for_mode,
    hiz_mip_level_count, hiz_pyramid_byte_size, phase2_header_words, phase2_input_byte_size, phase2_input_word_count,
    phase2_items_word_offset, should_reallocate_buffer,
};
use crate::opaque_batches::{AlphaVariant, BatchPipelineSpec, OpaqueBucket};

use super::{MeshRef, entry};

#[test]
fn hiz_pyramid_layout_handles_zero_even_odd_and_clamped_dims() {
    assert_eq!(hiz_mip_level_count(0, 10, DEFAULT_HIZ_MAX_MIPS), 0);
    assert_eq!(hiz_mip_level_count(10, 0, DEFAULT_HIZ_MAX_MIPS), 0);
    assert_eq!(hiz_mip_level_count(16, 16, 0), 0);

    let one = HiZPyramidLayout::new(1, 1, DEFAULT_HIZ_MAX_MIPS);
    assert_eq!(one.mip_count, 1);
    assert_eq!(one.byte_size, 4);

    // 5x3 -> 5x3 (15) + 2x1 (2) + 1x1 (1) = 18 f32s = 72 bytes.
    let odd = HiZPyramidLayout::new(5, 3, DEFAULT_HIZ_MAX_MIPS);
    assert_eq!(odd.mip_count, 3);
    assert_eq!(odd.byte_size, 72);
    assert_eq!(hiz_pyramid_byte_size(5, 3, 3), 72);

    // Clamped at 10 mips for 1920x1080.
    let clamped = HiZPyramidLayout::new(1920, 1080, DEFAULT_HIZ_MAX_MIPS);
    assert_eq!(clamped.mip_count, 10);
    assert_eq!(
        HiZPyramidLayout::new(1920, 1080, 20).mip_count,
        11,
        "unclamped natural mip count for 1920x1080 is 11"
    );
}

#[test]
fn hiz_history_layout_and_reallocation_checks() {
    let layout = HiZPyramidLayout::new(64, 64, DEFAULT_HIZ_MAX_MIPS);
    let other = HiZPyramidLayout::new(128, 64, DEFAULT_HIZ_MAX_MIPS);
    let empty = HiZPyramidLayout::new(0, 0, DEFAULT_HIZ_MAX_MIPS);

    assert!(history_matches_layout(true, Some(layout), layout));
    assert!(!history_matches_layout(false, Some(layout), layout));
    assert!(!history_matches_layout(true, Some(other), layout));
    assert!(!history_matches_layout(true, None, layout));
    assert!(!history_matches_layout(true, Some(empty), empty));

    assert!(should_reallocate_buffer(None, 72));
    assert!(should_reallocate_buffer(Some(64), 72));
    assert!(!should_reallocate_buffer(Some(72), 72));
    assert!(!should_reallocate_buffer(Some(128), 72));
    assert!(should_reallocate_buffer(Some(0), 0));
    assert!(!should_reallocate_buffer(Some(4), 0));
}

#[test]
fn hiz_batch_limits_and_phase2_input_sizing_match_gbuffer_prefix() {
    let pbr = BatchPipelineSpec::Pbr {
        crossfade: false,
        double_sided: false,
        shader: crate::draw::DrawShader::Builtin,
    };
    let unlit = BatchPipelineSpec::Unlit {
        alpha: AlphaVariant::Opaque,
        double_sided: false,
        shader: crate::draw::DrawShader::Builtin,
    };
    let sources = vec![
        entry(OpaqueBucket::Unlit, unlit, 2, MeshRef(1, 2, 0, 72, 48), 5, 5),
        entry(OpaqueBucket::GBuffer, pbr.clone(), 1, MeshRef(1, 2, 0, 0, 0), 1, 1),
        entry(OpaqueBucket::GBuffer, pbr.clone(), 1, MeshRef(1, 2, 0, 0, 0), 2, 2),
        entry(OpaqueBucket::GBuffer, pbr, 1, MeshRef(1, 2, 0, 36, 24), 3, 3),
    ];

    let plan = build_opaque_batch_plan(sources, vec![0xFF, 0], true, 256);
    assert_eq!(plan.batches().len(), 3);
    assert_eq!(gbuffer_batch_limit(&plan), 2);
    assert_eq!(hiz_batch_limit_for_mode(&plan, true), 2);
    assert_eq!(hiz_batch_limit_for_mode(&plan, false), 3);

    assert_eq!(phase2_items_word_offset(3), 4);
    assert_eq!(phase2_input_word_count(3, 4), 20);
    assert_eq!(phase2_input_byte_size(3, 4), 80);
    assert_eq!(phase2_input_byte_size(0, 0), 4);

    // Header holds [0 (rejected_count), batch_compact_offsets...] matching the 3 batches.
    assert_eq!(phase2_header_words(&plan), vec![0, 0, 2, 3]);

    let layout = HiZPyramidLayout::new(128, 64, DEFAULT_HIZ_MAX_MIPS);
    let vp = Mat4::from_scale(glam::Vec3::splat(2.0));
    let p1_deferred = hiz_phase1_params(&plan, vp, layout, true);
    assert_eq!(p1_deferred.phase2_items_word_offset, 4);
    assert_eq!(p1_deferred.hiz_batch_limit, 2);
    assert_eq!(p1_deferred.hiz_mip_count, layout.mip_count);
    assert_eq!(p1_deferred.viewport_size, [128.0, 64.0]);

    let p1_forward = hiz_phase1_params(&plan, vp, layout, false);
    assert_eq!(p1_forward.phase2_items_word_offset, 0);
    assert_eq!(p1_forward.hiz_batch_limit, 3);

    let p2 = hiz_phase2_params(&plan, vp, layout);
    assert_eq!(p2.visibility_word_count, 1);
    assert_eq!(p2.phase2_items_word_offset, 4);
    assert_eq!(p2.hiz_batch_limit, 2);

    let compact_p2 = compact_params_for_phase2(&plan);
    assert_eq!(compact_p2.cull_mode, CULL_MODE_PHASE2_LIST);
    assert_eq!(compact_p2.visibility_word_count, 1);
    assert_eq!(compact_p2.items_word_offset, 4);
    assert_eq!(compact_p2.item_count, 4);
}

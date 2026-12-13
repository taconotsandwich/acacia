use super::*;
use crate::effect::StretchConfig;
use crate::render::draw_ring::draw_slot_stride;
use crate::render::targets::{BLEND_MODES, VfxDrawUniform, blend_pipeline_state, blend_slot};
use std::collections::HashSet;

#[test]
fn draw_uniform_layout_matches_shader() {
    assert_eq!(std::mem::size_of::<VfxDrawUniform>(), 16);
}

#[test]
fn only_stretched_billboards_turn_the_stretch_on() {
    let plain = RenderConfig::default();
    assert_eq!(VfxDrawUniform::for_render(&plain).stretch[2], 0.0);
    let render = RenderConfig {
        mode: RenderMode::StretchedBillboard,
        stretch: StretchConfig {
            length_scale: 2.0,
            velocity_scale: 0.25,
        },
        ..Default::default()
    };
    assert_eq!(VfxDrawUniform::for_render(&render).stretch, [2.0, 0.25, 1.0, 0.0]);
}

#[test]
fn invalid_stretch_scales_draw_unstretched_lengths() {
    let render = RenderConfig {
        mode: RenderMode::StretchedBillboard,
        stretch: StretchConfig {
            length_scale: f32::NAN,
            velocity_scale: -1.0,
        },
        ..Default::default()
    };
    assert_eq!(VfxDrawUniform::for_render(&render).stretch, [0.0, 0.0, 1.0, 0.0]);
}

#[test]
fn draw_slots_respect_the_dynamic_offset_alignment() {
    assert_eq!(draw_slot_stride(16, 256), 256);
    assert_eq!(draw_slot_stride(16, 1), 16);
    assert_eq!(draw_slot_stride(300, 256), 512);
}

#[test]
fn every_blend_mode_has_its_own_pipeline_slot() {
    let slots: HashSet<usize> = BLEND_MODES.iter().map(|blend| blend_slot(*blend)).collect();
    assert_eq!(slots.len(), BLEND_MODES.len());
    for (slot, blend) in BLEND_MODES.iter().enumerate() {
        assert_eq!(blend_slot(*blend), slot);
    }
}

#[test]
fn blend_states_give_each_mode_its_equation() {
    use acacia_rhi::BlendFactor::{Dst, One, OneMinusSrcAlpha, SrcAlpha, Zero};
    let factors = |blend| {
        let (state, entry) = blend_pipeline_state(blend);
        (
            state.color.src_factor,
            state.color.dst_factor,
            state.alpha.src_factor,
            state.alpha.dst_factor,
            entry,
        )
    };
    assert_eq!(
        factors(BlendMode::Alpha),
        (SrcAlpha, OneMinusSrcAlpha, One, OneMinusSrcAlpha, "fs_main")
    );
    assert_eq!(factors(BlendMode::Additive), (SrcAlpha, One, Zero, One, "fs_main"));
    assert_eq!(
        factors(BlendMode::Premultiplied),
        (One, OneMinusSrcAlpha, One, OneMinusSrcAlpha, "fs_premultiplied")
    );
    assert_eq!(
        factors(BlendMode::Multiply),
        (Dst, OneMinusSrcAlpha, Zero, One, "fs_multiply")
    );
}

#[test]
fn every_fragment_entry_point_exists_in_the_shader() {
    let library = crate::test_support::shader_library();
    let package = library
        .package(&acacia_shader::VariantKey::new("vfx_draw_gpu", Default::default()))
        .expect("the GPU particle draw package is baked");
    for blend in BLEND_MODES {
        let (_, entry) = blend_pipeline_state(blend);
        assert!(
            package
                .entries()
                .iter()
                .any(|point| point.stage == acacia_rhi::ShaderStage::Fragment && point.name == entry),
            "draw_gpu.wgsl has no `{entry}`"
        );
    }
}

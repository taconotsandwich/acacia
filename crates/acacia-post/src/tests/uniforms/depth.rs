use crate::{uniform_layout as layout, uniforms::*};
use encase::ShaderSize;
use glam::{Mat4, UVec2, Vec2};

fn matrix(start: f32) -> Mat4 {
    Mat4::from_cols_array(&std::array::from_fn(|i| start + i as f32))
}

#[test]
fn every_ssao_upload_byte_matches_wgsl() {
    let params = SsaoParamsGpu {
        inv_proj: matrix(1.0),
        proj: matrix(17.0),
        view: matrix(33.0),
        radius: 0.25,
        bias: -0.5,
        sample_count: 37,
        viewport_size: Vec2::new(1920.0, 1080.0),
        _padding: Vec2::ZERO,
    };
    let mut expected = [0; 224];
    layout::put_floats(
        &mut expected,
        0,
        &std::array::from_fn::<_, 48, _>(|i| i as f32 + 1.0),
    );
    layout::put_floats(&mut expected, 192, &[0.25, -0.5]);
    expected[200..204].copy_from_slice(&37u32.to_le_bytes());
    layout::put_floats(&mut expected, 208, &[1920.0, 1080.0]);
    assert_eq!(params.encode(), expected);
    assert_eq!(params.encode()[204..208], [0; 4]);
}

#[test]
fn every_ssr_upload_byte_matches_wgsl() {
    let params = SsrParamsGpu {
        proj: matrix(1.0),
        inv_proj: matrix(17.0),
        inv_view: matrix(33.0),
        view: matrix(49.0),
        prev_view_proj: matrix(65.0),
        inv_prev_view_proj: matrix(81.0),
        viewport_size: Vec2::new(1920.0, 1080.0),
        max_steps: 61,
        thickness: 0.25,
        max_distance: 400.0,
        exposure_ratio: 0.5,
        hiz_mip_count: 10,
        history_valid: 1,
    };
    let mut expected = [0; 416];
    layout::put_floats(
        &mut expected,
        0,
        &std::array::from_fn::<_, 96, _>(|i| i as f32 + 1.0),
    );
    layout::put_floats(&mut expected, 384, &[1920.0, 1080.0]);
    expected[392..396].copy_from_slice(&61u32.to_le_bytes());
    layout::put_floats(&mut expected, 396, &[0.25, 400.0, 0.5]);
    expected[408..412].copy_from_slice(&10u32.to_le_bytes());
    expected[412..416].copy_from_slice(&1u32.to_le_bytes());
    assert_eq!(params.encode(), expected);
}

#[test]
fn every_temporal_upload_byte_matches_wgsl() {
    let ssao = SsaoTemporalParamsGpu {
        view_proj: matrix(1.0),
        inv_view_proj: matrix(17.0),
        prev_view_proj: matrix(33.0),
        inv_prev_view_proj: matrix(49.0),
        viewport_size: Vec2::new(1920.0, 1080.0),
        history_weight: 0.75,
        depth_reject: 0.125,
    };
    let ssr = SsrTemporalParamsGpu {
        view_proj: matrix(1.0),
        inv_view_proj: matrix(17.0),
        prev_view_proj: matrix(33.0),
        inv_prev_view_proj: matrix(49.0),
        viewport_size: Vec2::new(1920.0, 1080.0),
        history_weight: 0.75,
        depth_reject: 0.125,
        exposure_ratio: 2.5,
    };
    let mut expected = [0; 272];
    layout::put_floats(
        &mut expected,
        0,
        &std::array::from_fn::<_, 64, _>(|i| i as f32 + 1.0),
    );
    layout::put_floats(&mut expected, 256, &[1920.0, 1080.0, 0.75, 0.125]);
    assert_eq!(ssao.encode(), expected);
    let mut expected_ssr = [0; 288];
    expected_ssr[..272].copy_from_slice(&expected);
    layout::put_floats(&mut expected_ssr, 272, &[2.5]);
    assert_eq!(ssr.encode(), expected_ssr);
}

#[test]
fn hiz_preserves_all_32_upload_bytes() {
    for src_offset in [0, 0xdead_beef] {
        let params = HiZParamsGpu {
            src_offset,
            dst_offset: 0xabcd_1234,
            src_dims: UVec2::new(1920, 1080),
            dst_dims: UVec2::new(960, 540),
        };
        let expected: Vec<_> = [src_offset, 0xabcd_1234, 1920, 1080, 960, 540, 0, 0]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        assert_eq!(params.encode().as_slice(), expected);
    }
    assert_eq!(HiZParamsGpu::SHADER_SIZE.get(), 24);
}

#[test]
fn every_exposure_histogram_upload_byte_matches_wgsl() {
    let params = ExposureHistogramParamsGpu {
        grid: UVec2::new(256, 144),
        min_log2: -16.0,
        log2_range: 32.0,
        metering: 2,
    };
    let mut expected = [0; 24];
    expected[0..4].copy_from_slice(&256u32.to_le_bytes());
    expected[4..8].copy_from_slice(&144u32.to_le_bytes());
    layout::put_floats(&mut expected, 8, &[-16.0, 32.0]);
    expected[16..20].copy_from_slice(&2u32.to_le_bytes());
    assert_eq!(params.encode(), expected);
}

#[test]
fn every_depth_of_field_upload_byte_matches_wgsl() {
    let params = DepthOfFieldParamsGpu {
        coc_scale: 0.25,
        focus_distance: 2.0,
        max_radius: 0.015,
        near: 0.1,
        far: 1000.0,
        blade_count: 7,
        blade_angle: 0.5,
        _padding: 0.0,
    };
    let mut expected = [0; 32];
    layout::put_floats(&mut expected, 0, &[0.25, 2.0, 0.015, 0.1, 1000.0]);
    expected[20..24].copy_from_slice(&7u32.to_le_bytes());
    layout::put_floats(&mut expected, 24, &[0.5]);
    assert_eq!(params.encode(), expected);
}

#[test]
fn every_temporal_aa_upload_byte_matches_wgsl() {
    let params = TemporalAaParamsGpu {
        inv_view_proj: matrix(1.0),
        unjittered_view_proj: matrix(17.0),
        prev_view_proj: matrix(33.0),
        camera_position: glam::Vec3::new(1.0, 2.0, 3.0),
        perspective: 1,
        jitter: Vec2::new(0.25, -0.5),
        texel_size: Vec2::new(0.5, 0.25),
        current_frame_weight: 0.1,
        sharpness: 0.2,
        anti_flicker: 0.5,
        exposure_ratio: 2.0,
        quality: 2,
        history_valid: 1,
        has_motion: 1,
        has_reactive: 1,
    };
    let mut expected = [0; 256];
    layout::put_floats(
        &mut expected,
        0,
        &std::array::from_fn::<_, 48, _>(|i| i as f32 + 1.0),
    );
    layout::put_floats(&mut expected, 192, &[1.0, 2.0, 3.0]);
    expected[204..208].copy_from_slice(&1u32.to_le_bytes());
    layout::put_floats(
        &mut expected,
        208,
        &[0.25, -0.5, 0.5, 0.25, 0.1, 0.2, 0.5, 2.0],
    );
    for (offset, value) in [(240, 2u32), (244, 1), (248, 1), (252, 1)] {
        expected[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    assert_eq!(params.encode(), expected);
}

#[test]
fn every_motion_blur_upload_byte_matches_wgsl() {
    let params = MotionBlurParamsGpu {
        inv_view_proj: matrix(1.0),
        unjittered_view_proj: matrix(17.0),
        prev_view_proj: matrix(33.0),
        camera_position: glam::Vec3::new(1.0, 2.0, 3.0),
        perspective: 1,
        view_size: Vec2::new(64.0, 32.0),
        jitter_uv: Vec2::new(0.25, -0.5),
        amount: 0.5,
        max_radius: 0.1,
        sample_count: 24,
        has_motion: 1,
        has_reactive: 1,
        tile_size: 4,
        near: 0.1,
        far: 1000.0,
    };
    let mut expected = [0; 256];
    layout::put_floats(
        &mut expected,
        0,
        &std::array::from_fn::<_, 48, _>(|i| i as f32 + 1.0),
    );
    layout::put_floats(&mut expected, 192, &[1.0, 2.0, 3.0]);
    expected[204..208].copy_from_slice(&1u32.to_le_bytes());
    layout::put_floats(&mut expected, 208, &[64.0, 32.0, 0.25, -0.5, 0.5, 0.1]);
    for (offset, value) in [(232, 24u32), (236, 1), (240, 1), (244, 4)] {
        expected[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    layout::put_floats(&mut expected, 248, &[0.1, 1000.0]);
    assert_eq!(params.encode(), expected);
}

#[cfg(feature = "shader-authoring")]
mod shader_tests {
    use super::*;
    use encase::ShaderType;
    fn layouts() -> Vec<layout::Layout> {
        vec![
            layout::Layout {
                name: "HiZParams",
                size: HiZParamsGpu::SHADER_SIZE.get(),
                fields: ["src_offset", "dst_offset", "src_dims", "dst_dims"]
                    .into_iter()
                    .enumerate()
                    .map(|(i, name)| (name, HiZParamsGpu::METADATA.offset(i)))
                    .collect(),
            },
            layout::Layout {
                name: "DepthOfFieldParams",
                size: DepthOfFieldParamsGpu::SHADER_SIZE.get(),
                fields: [
                    "coc_scale",
                    "focus_distance",
                    "max_radius",
                    "near",
                    "far",
                    "blade_count",
                    "blade_angle",
                    "_padding",
                ]
                .into_iter()
                .enumerate()
                .map(|(i, name)| (name, DepthOfFieldParamsGpu::METADATA.offset(i)))
                .collect(),
            },
            layout::Layout {
                name: "MotionBlurParams",
                size: MotionBlurParamsGpu::SHADER_SIZE.get(),
                fields: [
                    "inv_view_proj",
                    "unjittered_view_proj",
                    "prev_view_proj",
                    "camera_position",
                    "perspective",
                    "view_size",
                    "jitter_uv",
                    "amount",
                    "max_radius",
                    "sample_count",
                    "has_motion",
                    "has_reactive",
                    "tile_size",
                    "near",
                    "far",
                ]
                .into_iter()
                .enumerate()
                .map(|(i, name)| (name, MotionBlurParamsGpu::METADATA.offset(i)))
                .collect(),
            },
            layout::Layout {
                name: "TemporalAaParams",
                size: TemporalAaParamsGpu::SHADER_SIZE.get(),
                fields: [
                    "inv_view_proj",
                    "unjittered_view_proj",
                    "prev_view_proj",
                    "camera_position",
                    "perspective",
                    "jitter",
                    "texel_size",
                    "current_frame_weight",
                    "sharpness",
                    "anti_flicker",
                    "exposure_ratio",
                    "quality",
                    "history_valid",
                    "has_motion",
                    "has_reactive",
                ]
                .into_iter()
                .enumerate()
                .map(|(i, name)| (name, TemporalAaParamsGpu::METADATA.offset(i)))
                .collect(),
            },
            layout::Layout {
                name: "HistogramParams",
                size: ExposureHistogramParamsGpu::SHADER_SIZE.get(),
                fields: ["grid", "min_log2", "log2_range", "metering"]
                    .into_iter()
                    .enumerate()
                    .map(|(i, name)| (name, ExposureHistogramParamsGpu::METADATA.offset(i)))
                    .collect(),
            },
            layout::Layout {
                name: "SsaoParams",
                size: SsaoParamsGpu::SHADER_SIZE.get(),
                fields: [
                    "inv_proj",
                    "proj",
                    "view",
                    "radius",
                    "bias",
                    "sample_count",
                    "viewport_size",
                    "_padding",
                ]
                .into_iter()
                .enumerate()
                .map(|(i, name)| (name, SsaoParamsGpu::METADATA.offset(i)))
                .collect(),
            },
            layout::Layout {
                name: "SsrParams",
                size: SsrParamsGpu::SHADER_SIZE.get(),
                fields: [
                    "proj",
                    "inv_proj",
                    "inv_view",
                    "view",
                    "prev_view_proj",
                    "inv_prev_view_proj",
                    "viewport_size",
                    "max_steps",
                    "thickness",
                    "max_distance",
                    "exposure_ratio",
                    "hiz_mip_count",
                    "history_valid",
                ]
                .into_iter()
                .enumerate()
                .map(|(i, name)| (name, SsrParamsGpu::METADATA.offset(i)))
                .collect(),
            },
            layout::Layout {
                name: "SsaoTemporalParams",
                size: SsaoTemporalParamsGpu::SHADER_SIZE.get(),
                fields: [
                    "view_proj",
                    "inv_view_proj",
                    "prev_view_proj",
                    "inv_prev_view_proj",
                    "viewport_size",
                    "history_weight",
                    "depth_reject",
                ]
                .into_iter()
                .enumerate()
                .map(|(i, name)| (name, SsaoTemporalParamsGpu::METADATA.offset(i)))
                .collect(),
            },
            layout::Layout {
                name: "SsrTemporalParams",
                size: SsrTemporalParamsGpu::SHADER_SIZE.get(),
                fields: [
                    "view_proj",
                    "inv_view_proj",
                    "prev_view_proj",
                    "inv_prev_view_proj",
                    "viewport_size",
                    "history_weight",
                    "depth_reject",
                    "exposure_ratio",
                ]
                .into_iter()
                .enumerate()
                .map(|(i, name)| (name, SsrTemporalParamsGpu::METADATA.offset(i)))
                .collect(),
            },
        ]
    }

    fn shader() -> String {
        layout::registered_struct("hiz_build", "HiZParams")
            + &layout::registered_struct("depth_of_field", "DepthOfFieldParams")
            + &layout::registered_struct("temporal_aa", "TemporalAaParams")
            + &layout::registered_struct("motion_blur", "MotionBlurParams")
            + &layout::registered_struct("exposure_histogram", "HistogramParams")
            + &layout::registered_struct("ssao_f32", "SsaoParams")
            + &layout::registered_struct("ssr_f32", "SsrParams")
            + &layout::registered_struct("ssao_temporal", "SsaoTemporalParams")
            + &layout::registered_struct("ssr_temporal", "SsrTemporalParams")
            + "\n@compute @workgroup_size(1) fn main() {}"
    }

    #[test]
    fn depth_layouts_match_wgsl_and_spirv() {
        layout::check(&shader(), &layouts());
    }

    #[test]
    #[ignore = "requires the native Metal compiler; compilation only, not GPU execution"]
    fn depth_layouts_compile_as_msl() {
        layout::compile_msl(&layout::check(&shader(), &layouts()), "depth");
    }
}

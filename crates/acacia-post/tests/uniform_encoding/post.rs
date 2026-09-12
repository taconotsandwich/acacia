use super::{layout, uniforms::*};
use encase::{ShaderSize, ShaderType};
use glam::Vec2;

fn float_bytes(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

#[test]
fn every_fullscreen_upload_byte_matches_shader_words() {
    for value in [1.25, -0.0, f32::from_bits(0x7fc0_1234)] {
        let tonemap = TonemapParamsGpu {
            exposure: value,
            contrast: 2.5,
            _padding: Vec2::ZERO,
        };
        assert_eq!(
            tonemap.encode().as_slice(),
            float_bytes(&[value, 2.5, 0.0, 0.0])
        );
        let prefilter = BloomPrefilterParamsGpu {
            threshold: value,
            knee: 0.5,
            _padding: Vec2::ZERO,
        };
        assert_eq!(
            prefilter.encode().as_slice(),
            float_bytes(&[value, 0.5, 0.0, 0.0])
        );
        let blur = BloomBlurParamsGpu {
            texel_size: Vec2::new(value, 0.25),
            radius: 7.0,
            _padding: 0.0,
        };
        assert_eq!(
            blur.encode().as_slice(),
            float_bytes(&[value, 0.25, 7.0, 0.0])
        );
        let combine = BloomCombineParamsGpu {
            intensity: value,
            scatter: 0.75,
            _padding: Vec2::ZERO,
        };
        assert_eq!(
            combine.encode().as_slice(),
            float_bytes(&[value, 0.75, 0.0, 0.0])
        );
        let aa = AntiAliasingParamsGpu {
            texel_size: Vec2::new(value, 0.125),
            quality: 3.0,
            sharpness: 0.375,
        };
        assert_eq!(
            aa.encode().as_slice(),
            float_bytes(&[value, 0.125, 3.0, 0.375])
        );
        let grading = ColorGradingParamsGpu {
            post_exposure: value,
            contrast: 2.0,
            saturation: 3.0,
            temperature: -4.0,
            tint: 5.0,
            _pad0: 0.0,
            _pad1: 0.0,
            _pad2: 0.0,
        };
        assert_eq!(
            grading.encode().as_slice(),
            float_bytes(&[value, 2.0, 3.0, -4.0, 5.0, 0.0, 0.0, 0.0])
        );
    }
}

fn layouts() -> Vec<layout::Layout> {
    vec![
        layout::Layout {
            name: "TonemapParams",
            size: TonemapParamsGpu::SHADER_SIZE.get(),
            fields: ["exposure", "contrast", "_padding"]
                .into_iter()
                .enumerate()
                .map(|(i, name)| (name, TonemapParamsGpu::METADATA.offset(i)))
                .collect(),
        },
        layout::Layout {
            name: "AntiAliasingParams",
            size: AntiAliasingParamsGpu::SHADER_SIZE.get(),
            fields: ["texel_size", "quality", "sharpness"]
                .into_iter()
                .enumerate()
                .map(|(i, name)| (name, AntiAliasingParamsGpu::METADATA.offset(i)))
                .collect(),
        },
        layout::Layout {
            name: "ColorGradingParams",
            size: ColorGradingParamsGpu::SHADER_SIZE.get(),
            fields: [
                "post_exposure",
                "contrast",
                "saturation",
                "temperature",
                "tint",
                "pad0",
                "pad1",
                "pad2",
            ]
            .into_iter()
            .enumerate()
            .map(|(i, name)| (name, ColorGradingParamsGpu::METADATA.offset(i)))
            .collect(),
        },
    ]
}

fn shader() -> String {
    // Tonemap's authoritative WGSL is a concat! in fullscreen.rs.
    let fullscreen = include_str!("../../src/fullscreen.rs");
    let start = fullscreen.find("\"struct TonemapParams {\\n\"").unwrap();
    let end = fullscreen[start..].find("\"};\\n\\n\"").unwrap() + start;
    let tonemap: String = fullscreen[start..end]
        .trim_end()
        .lines()
        .map(|line| {
            line.trim()
                .strip_prefix('"')
                .unwrap()
                .strip_suffix("\",")
                .unwrap()
                .replace("\\n", "\n")
        })
        .collect();
    tonemap
        + "};\n"
        + &layout::shader_struct(
            include_str!("../../../../shaders/post/anti_aliasing.wgsl"),
            "AntiAliasingParams",
        )
        + &layout::shader_struct(
            include_str!("../../../../shaders/post/color_grading.wgsl"),
            "ColorGradingParams",
        )
        + "\n@compute @workgroup_size(1) fn main() {}"
}

fn bloom_layouts() -> Vec<layout::Layout> {
    // The three bloom entry points share four shader scalar slots.
    let prefilter = [0, 1, 2].map(|i| BloomPrefilterParamsGpu::METADATA.offset(i));
    let blur = [0, 1, 2].map(|i| BloomBlurParamsGpu::METADATA.offset(i));
    let combine = [0, 1, 2].map(|i| BloomCombineParamsGpu::METADATA.offset(i));
    vec![
        layout::Layout {
            name: "BloomParams",
            size: BloomPrefilterParamsGpu::SHADER_SIZE.get(),
            fields: vec![
                ("x", prefilter[0]),
                ("y", prefilter[1]),
                ("z", prefilter[2]),
                ("w", prefilter[2] + 4),
            ],
        },
        layout::Layout {
            name: "BloomParams",
            size: BloomBlurParamsGpu::SHADER_SIZE.get(),
            fields: vec![
                ("x", blur[0]),
                ("y", blur[0] + 4),
                ("z", blur[1]),
                ("w", blur[2]),
            ],
        },
        layout::Layout {
            name: "BloomParams",
            size: BloomCombineParamsGpu::SHADER_SIZE.get(),
            fields: vec![
                ("x", combine[0]),
                ("y", combine[1]),
                ("z", combine[2]),
                ("w", combine[2] + 4),
            ],
        },
    ]
}

fn bloom_shader() -> String {
    layout::shader_struct(
        include_str!("../../../../shaders/post/bloom.wgsl"),
        "BloomParams",
    ) + "\n@compute @workgroup_size(1) fn main() {}"
}

#[test]
fn fullscreen_layouts_match_wgsl_and_spirv() {
    layout::check(&shader(), &layouts());
    layout::check(&bloom_shader(), &bloom_layouts());
}

#[test]
#[ignore = "requires the native Metal compiler; compilation only, not GPU execution"]
fn fullscreen_layouts_compile_as_msl() {
    layout::compile_msl(&layout::check(&shader(), &layouts()), "fullscreen");
    layout::compile_msl(&layout::check(&bloom_shader(), &bloom_layouts()), "bloom");
}

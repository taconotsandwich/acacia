use crate::uniforms::*;
use glam::Vec2;

fn float_bytes(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

#[test]
fn every_fullscreen_upload_byte_matches_shader_words() {
    for value in [1.25, -0.0, f32::from_bits(0x7fc0_1234)] {
        let tonemap = TonemapParamsGpu {
            contrast: value,
            _padding0: 0.0,
            _padding1: Vec2::ZERO,
        };
        assert_eq!(tonemap.encode().as_slice(), float_bytes(&[value, 0.0, 0.0, 0.0]));
        let prefilter = BloomPrefilterParamsGpu {
            threshold: value,
            knee: 0.5,
            _padding: Vec2::ZERO,
        };
        assert_eq!(prefilter.encode().as_slice(), float_bytes(&[value, 0.5, 0.0, 0.0]));
        let combine = BloomCombineParamsGpu {
            intensity: value,
            scatter: 0.75,
            _padding: Vec2::ZERO,
        };
        assert_eq!(combine.encode().as_slice(), float_bytes(&[value, 0.75, 0.0, 0.0]));
        let aa = AntiAliasingParamsGpu {
            texel_size: Vec2::new(value, 0.125),
            quality: 3.0,
            sharpness: 0.375,
        };
        assert_eq!(aa.encode().as_slice(), float_bytes(&[value, 0.125, 3.0, 0.375]));
        let composite = CompositeParamsGpu {
            exponent: value,
            _padding0: 0.0,
            _padding1: Vec2::ZERO,
        };
        assert_eq!(composite.encode().as_slice(), float_bytes(&[value, 0.0, 0.0, 0.0]));
    }
}

#[test]
fn the_composite_raises_colours_to_the_inverse_of_the_brightness() {
    for (brightness, exponent) in [(1.0, 1.0), (2.0, 0.5), (0.5, 2.0), (1.25, 0.8)] {
        let params = CompositeParamsGpu::for_brightness(brightness);
        assert_eq!(params.exponent, exponent, "{brightness}");
        assert_eq!(params.encode().as_slice(), float_bytes(&[exponent, 0.0, 0.0, 0.0]));
    }
}

#[test]
fn a_brightness_at_either_end_keeps_the_exponent_finite_and_normal() {
    for brightness in [1e-40, f32::from_bits(1), f32::MIN_POSITIVE / 4.0] {
        let exponent = CompositeParamsGpu::for_brightness(brightness).exponent;
        assert_eq!(exponent, f32::MAX, "{brightness:e} would give infinity");
    }
    for brightness in [3.4e38, f32::MAX] {
        let exponent = CompositeParamsGpu::for_brightness(brightness).exponent;
        assert_eq!(exponent, f32::MIN_POSITIVE, "{brightness:e} would give a subnormal");
    }
    assert!(CompositeParamsGpu::for_brightness(1e-30).exponent.is_normal());
    assert_eq!(CompositeParamsGpu::for_brightness(1e-30).exponent, 1e-30_f32.recip());
}

#[cfg(feature = "shader-authoring")]
mod shader_tests {
    use super::*;
    use crate::uniform_layout as layout;
    use encase::{ShaderSize, ShaderType};
    fn layouts() -> Vec<layout::Layout> {
        vec![
            layout::Layout {
                name: "TonemapParams",
                size: TonemapParamsGpu::SHADER_SIZE.get(),
                fields: ["contrast", "_padding0", "_padding1"]
                    .into_iter()
                    .enumerate()
                    .map(|(i, name)| (name, TonemapParamsGpu::METADATA.offset(i)))
                    .collect(),
            },
            layout::Layout {
                name: "CompositeParams",
                size: CompositeParamsGpu::SHADER_SIZE.get(),
                fields: ["exponent", "_padding0", "_padding1"]
                    .into_iter()
                    .enumerate()
                    .map(|(i, name)| (name, CompositeParamsGpu::METADATA.offset(i)))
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
        ]
    }

    fn shader() -> String {
        layout::registered_struct("fullscreen_tonemap", "TonemapParams")
            + &layout::registered_struct("post_composite", "CompositeParams")
            + &layout::registered_struct("anti_aliasing", "AntiAliasingParams")
            + "\n@compute @workgroup_size(1) fn main() {}"
    }

    fn bloom_layouts() -> Vec<layout::Layout> {
        // The bloom entry points share four shader scalar slots.
        let prefilter = [0, 1, 2].map(|i| BloomPrefilterParamsGpu::METADATA.offset(i));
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
        layout::registered_struct("bloom_f32", "BloomParams") + "\n@compute @workgroup_size(1) fn main() {}"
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
}

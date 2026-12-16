use acacia_ecs::World;
use acacia_ffi_abi::Out;
use acacia_gpu::TextureFormat as GpuTextureFormat;
use acacia_gpu::TextureStore;
use acacia_gpu::render_texture::RenderTextureRegistry;
use acacia_gpu::runtime_texture::RuntimeTextureRegistry;
use acacia_rhi::TextureFormat;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::*;
use crate::texture::{acacia_render_texture_create, acacia_runtime_texture_create};

#[test]
fn build_blit_pixels_handles_dimensions_offsets_and_formats() {
    assert_eq!(
        build_blit_pixels(&[], 2, 0, GpuTextureFormat::Rgba8Unorm, 2, 2, TextureFormat::Rgba8Unorm),
        None
    );
    assert_eq!(blit_target_bytes_per_pixel(TextureFormat::Depth32Float), None);

    // 2x2 RGBA8 source: row 0 = [(255, 0, 0, 255), (0, 51, 0, 255)], row 1 = [(0, 0, 255, 255), (255, 255, 0, 255)].
    let src = [
        255, 0, 0, 255, 0, 51, 0, 255, // row 0
        0, 0, 255, 255, 255, 255, 0, 255, // row 1
    ];
    let (dst, bpp) = build_blit_pixels(
        &src,
        2,
        2,
        GpuTextureFormat::Rgba8Unorm,
        2,
        2,
        TextureFormat::Rgba8Unorm,
    )
    .expect("2x2 Rgba8Unorm blit");
    assert_eq!(bpp, 4);
    assert_eq!(dst, src);

    assert_eq!(to_unorm8(0.5), 128);
    assert_eq!(to_unorm8(1.0), 255);
}

#[test]
fn build_blit_pixels_maps_source_columns_across_wider_textures() {
    let src = [
        10, 0, 0, 255, // x=0
        0, 20, 0, 255, // x=1
        0, 0, 30, 255, // x=2
        40, 50, 60, 255, // x=3
    ];
    let (same, bpp) = build_blit_pixels(
        &src,
        4,
        1,
        GpuTextureFormat::Rgba8Unorm,
        4,
        1,
        TextureFormat::Rgba8Unorm,
    )
    .expect("4x1 Rgba8Unorm blit");
    assert_eq!(bpp, 4);
    assert_eq!(same, src);

    let (downscaled, bpp) = build_blit_pixels(
        &src,
        4,
        1,
        GpuTextureFormat::Rgba8Unorm,
        2,
        1,
        TextureFormat::Rgba8Unorm,
    )
    .expect("4x1 to 2x1 Rgba8Unorm blit");
    assert_eq!(bpp, 4);
    assert_eq!(downscaled, [10, 0, 0, 255, 0, 0, 30, 255]);
}

#[test]
fn read_runtime_texture_pixel_covers_rg8_rgba8_and_bounds() {
    let rg = [10, 51];
    let p_rg = read_runtime_texture_pixel(&rg, 1, 1, GpuTextureFormat::Rg8Unorm, 0, 0).expect("1x1 Rg8Unorm");
    assert!((p_rg[1] - 51.0 / 255.0).abs() < 1e-6);

    let two_rgba = [1, 2, 3, 4, 10, 20, 30, 40];
    let second = read_runtime_texture_pixel(&two_rgba, 2, 1, GpuTextureFormat::Rgba8Unorm, 1, 0).expect("x=1, y=0");
    assert!((second[0] - 10.0 / 255.0).abs() < 1e-6);
    assert_eq!(
        read_runtime_texture_pixel(&two_rgba, 2, 1, GpuTextureFormat::Rgba8Unorm, 2, 0),
        None
    );
}

#[test]
fn half_float_conversions_cover_signs_subnormals_boundaries_and_specials() {
    assert_eq!(f32_to_f16_le_bytes(1.0), [0x00, 0x3C]);
    assert_eq!(f32_to_f16_le_bytes(-1.0), [0x00, 0xBC]);
    assert_eq!(f32_to_f16_le_bytes(1.5), [0x00, 0x3E]);

    let min_normal_f32 = f32::from_bits(113 << 23);
    assert_eq!(f32_to_f16_le_bytes(min_normal_f32), [0x00, 0x04]);
    let underflow_f32 = f32::from_bits(112 << 23);
    assert_eq!(f32_to_f16_le_bytes(underflow_f32), [0x00, 0x00]);
    assert_eq!(f32_to_f16_le_bytes(f32::INFINITY), [0x00, 0x7C]);

    assert_eq!(f16_from_le_bytes(0x00, 0xBC), -1.0);
    assert_eq!(f16_from_le_bytes(0x00, 0x44), 4.0);
    assert_eq!(f16_from_le_bytes(0x00, 0x02), 2.0_f32.powi(-15));
    assert_eq!(f16_from_le_bytes(0x01, 0x00), 2.0_f32.powi(-24));
    assert!(f16_from_le_bytes(0x00, 0x7E).is_nan());
}

#[test]
fn graphics_blit_refuses_a_missing_source_a_world_without_gpu_and_no_world() {
    let mut world = World::new();
    world.insert_resource(TextureStore::new());
    world.insert_resource(RuntimeTextureRegistry::new());
    world.insert_resource(RenderTextureRegistry::new());

    enter_world(&mut world, |_| {
        let mut src = 0_u64;
        assert_eq!(
            acacia_runtime_texture_create(4, 2, GpuTextureFormat::Rgba8Unorm as u8, Out::from(&mut src)),
            StatusCode::Ok
        );
        let mut dst = 0_u64;
        assert_eq!(
            acacia_render_texture_create(4, 2, GpuTextureFormat::Rgba8UnormSrgb as u8, Out::from(&mut dst)),
            StatusCode::Ok
        );
        let mut rejected = 0_u64;
        assert_eq!(
            acacia_runtime_texture_create(4, 2, GpuTextureFormat::Rgba32Float as u8, Out::from(&mut rejected)),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_render_texture_create(4, 2, GpuTextureFormat::Rgba8Unorm as u8, Out::from(&mut rejected)),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_graphics_blit(0, dst), StatusCode::InvalidArgument);
        assert_eq!(acacia_graphics_blit(src, dst), StatusCode::InternalError);
    })
    .expect("no world is bound");
    assert_eq!(acacia_graphics_blit(1, 2), StatusCode::InternalError);
}

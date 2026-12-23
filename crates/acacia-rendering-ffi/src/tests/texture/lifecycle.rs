use acacia_ecs::World;
use acacia_ffi_abi::Out;
use acacia_gpu::TextureFormat;
use acacia_gpu::render_texture::RenderTextureRegistry;
use acacia_gpu::runtime_texture::RuntimeTextureRegistry;
use acacia_rhi::GraphicsLimits;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::*;
use crate::texture::acacia_render_texture_create;

#[test]
fn texture_creation_reports_why_a_size_is_refused() {
    let mut world = World::new();
    world.insert_resource(RuntimeTextureRegistry::new());
    world.insert_resource(RenderTextureRegistry::new());
    let limit = GraphicsLimits::default().max_texture_dimension_2d;
    enter_world(&mut world, |_| {
        let mut handle = 0_u64;
        let refused = [
            (
                0,
                4,
                TextureFormat::Rgba8Unorm,
                "a non-zero width and height".to_owned(),
            ),
            (
                4,
                4,
                TextureFormat::Rgba32Float,
                "is not a runtime texture format".to_owned(),
            ),
            (
                u32::MAX,
                u32::MAX,
                TextureFormat::Rgba16Float,
                "more bytes than this machine can address".to_owned(),
            ),
            (
                limit + 1,
                1,
                TextureFormat::R8Unorm,
                format!("{limit} texels on a side"),
            ),
        ];
        for (width, height, format, reason) in refused {
            assert_eq!(
                acacia_runtime_texture_create(width, height, format as u8, Out::from(&mut handle)),
                StatusCode::InvalidArgument
            );
            assert!(peek_last_error().contains(&reason), "{}", peek_last_error());
            assert_eq!(handle, 0);
        }
        assert_eq!(
            acacia_runtime_texture_create(limit, 1, TextureFormat::R8Unorm as u8, Out::from(&mut handle)),
            StatusCode::Ok
        );
        assert_ne!(handle, 0);

        let mut target = 0_u64;
        assert_eq!(
            acacia_render_texture_create(
                limit + 1,
                1,
                TextureFormat::Rgba8UnormSrgb as u8,
                Out::from(&mut target)
            ),
            StatusCode::InvalidArgument
        );
        assert!(
            peek_last_error().contains(&format!("at most {limit} texels")),
            "{}",
            peek_last_error()
        );
        assert_eq!(target, 0);
    })
    .expect("no world is bound");
}

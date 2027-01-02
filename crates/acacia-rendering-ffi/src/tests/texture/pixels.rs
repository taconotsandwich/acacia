use acacia_ecs::World;
use acacia_ffi_abi::Out;
use acacia_gpu::TextureFormat;
use acacia_gpu::engine::runtime_texture_error_code;
use acacia_gpu::runtime_texture::RuntimeTextureRegistry;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::*;
use crate::rendering_error::{NO_ERROR, acacia_rendering_last_error};
use crate::texture::acacia_runtime_texture_create;

#[test]
fn set_and_get_pixel_rejects_either_negative_coordinate() {
    let mut world = World::new();
    world.insert_resource(RuntimeTextureRegistry::new());
    enter_world(&mut world, |_| {
        let mut handle = 0_u64;
        assert_eq!(
            acacia_runtime_texture_create(2, 2, TextureFormat::Rgba8Unorm as u8, Out::from(&mut handle)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_runtime_texture_set_pixel(handle, 1, 1, 0.2, 0.4, 0.6, 0.8),
            StatusCode::Ok
        );

        let (mut r, mut g, mut b, mut a) = (0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32);
        assert_eq!(
            acacia_runtime_texture_get_pixel(
                handle,
                -1,
                0,
                Out::from(&mut r),
                Out::from(&mut g),
                Out::from(&mut b),
                Out::from(&mut a),
            ),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            peek_last_error(),
            "pixel (4294967295, 0) is outside the runtime texture"
        );
        assert_eq!(
            acacia_runtime_texture_get_pixel(
                handle,
                0,
                -1,
                Out::from(&mut r),
                Out::from(&mut g),
                Out::from(&mut b),
                Out::from(&mut a),
            ),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            peek_last_error(),
            "pixel (0, 4294967295) is outside the runtime texture"
        );
        assert_eq!(
            acacia_runtime_texture_get_pixel(
                handle,
                1,
                1,
                Out::from(&mut r),
                Out::from(&mut g),
                Out::from(&mut b),
                Out::from(&mut a),
            ),
            StatusCode::Ok
        );
        assert!((g - 0.4).abs() < 0.01);
        assert_eq!(acacia_rendering_last_error(), NO_ERROR);

        assert_eq!(
            acacia_runtime_texture_set_pixel(handle, 2, 0, 0.0, 0.0, 0.0, 0.0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_rendering_last_error(),
            runtime_texture_error_code(RuntimeTextureError::PixelOutOfBounds { x: 2, y: 0 })
        );
        assert_eq!(
            acacia_runtime_texture_set_pixel(u64::MAX, 0, 0, 0.0, 0.0, 0.0, 0.0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_rendering_last_error(),
            runtime_texture_error_code(RuntimeTextureError::InvalidHandle)
        );
    })
    .expect("no world is bound");
}

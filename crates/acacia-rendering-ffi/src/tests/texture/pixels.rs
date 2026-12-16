use acacia_ecs::World;
use acacia_ffi_abi::Out;
use acacia_gpu::TextureFormat;
use acacia_gpu::runtime_texture::RuntimeTextureRegistry;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::*;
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
        assert_eq!(peek_last_error(), "pixel coordinates must be non-negative");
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
        assert_eq!(peek_last_error(), "pixel coordinates must be non-negative");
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
    })
    .expect("no world is bound");
}

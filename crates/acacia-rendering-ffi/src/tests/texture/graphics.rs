use acacia_core::AssetId;
use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_ecs::World;
use acacia_ffi_abi::Out;
use acacia_gpu::TextureFormat as GpuTextureFormat;
use acacia_gpu::TextureStore;
use acacia_gpu::runtime_render_texture::RuntimeRenderTextureRegistry;
use acacia_gpu::runtime_texture::RuntimeTextureRegistry;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::types::FfiTextureRef;

use super::*;
use crate::texture::{acacia_runtime_render_texture_create, acacia_runtime_texture_create};

#[test]
fn graphics_blit_refuses_null_nil_bad_wire_same_target_missing_gpu_and_no_world() {
    let mut world = World::new();
    world.insert_resource(TextureStore::new());
    world.insert_resource(RuntimeTextureRegistry::new());
    world.insert_resource(RuntimeRenderTextureRegistry::new());

    enter_world(&mut world, |_| {
        let mut src = 0_u64;
        assert_eq!(
            acacia_runtime_texture_create(4, 2, GpuTextureFormat::Rgba8Unorm as u8, Out::from(&mut src)),
            StatusCode::Ok
        );
        let mut dst = 0_u64;
        assert_eq!(
            acacia_runtime_render_texture_create(4, 2, GpuTextureFormat::Rgba8UnormSrgb as u8, Out::from(&mut dst)),
            StatusCode::Ok
        );
        let mut rejected = 0_u64;
        assert_eq!(
            acacia_runtime_texture_create(4, 2, GpuTextureFormat::Rgba32Float as u8, Out::from(&mut rejected)),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_runtime_render_texture_create(4, 2, GpuTextureFormat::Rgba8Unorm as u8, Out::from(&mut rejected)),
            StatusCode::InvalidArgument
        );

        let nil_ref = FfiTextureRef::default();
        let bad_wire = FfiTextureRef {
            kind: 99,
            ..FfiTextureRef::default()
        };
        let same_ref = FfiTextureRef::from(texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(dst)));
        let runtime_ref = FfiTextureRef::from(texture_ref_from_parts(TextureRefParts::RuntimeTexture(src)));
        let unloaded_asset = FfiTextureRef::from(texture_ref_from_parts(TextureRefParts::Texture(AssetId::new())));

        assert_eq!(acacia_graphics_blit(None, dst), StatusCode::InvalidArgument);
        assert_eq!(acacia_graphics_blit(Some(&nil_ref), dst), StatusCode::InvalidArgument);
        assert_eq!(acacia_graphics_blit(Some(&bad_wire), dst), StatusCode::InvalidArgument);
        assert_eq!(acacia_graphics_blit(Some(&same_ref), dst), StatusCode::InvalidArgument);
        assert_eq!(acacia_graphics_blit(Some(&runtime_ref), 0), StatusCode::InvalidArgument);
        // Without a GpuDevice in the world, live handles and assets fail with InternalError.
        assert_eq!(acacia_graphics_blit(Some(&runtime_ref), dst), StatusCode::InternalError);
        assert_eq!(
            acacia_graphics_blit(Some(&unloaded_asset), dst),
            StatusCode::InternalError
        );
    })
    .expect("no world is bound");
    let runtime_ref = FfiTextureRef::from(texture_ref_from_parts(TextureRefParts::RuntimeTexture(0x1_0000_0001)));
    assert_eq!(
        acacia_graphics_blit(Some(&runtime_ref), 0x1_0000_0002),
        StatusCode::InternalError
    );
}

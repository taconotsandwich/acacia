use acacia_ecs::World;
use acacia_gpu::api::TexelCopyTextureInfo;
use acacia_gpu::{GpuDevice, GpuTextureId, RuntimeRenderTextureEntry, RuntimeRenderTextureRegistry, TextureStore};
use acacia_rhi::{BufferDataLayout, Extent3d, Handle, Origin3d, TextureAspect};

const CAPTURE_WIDTH: u32 = 32;
const CAPTURE_HEIGHT: u32 = 24;

pub(crate) fn initialize_capture(
    world: &mut World,
    gpu: &GpuDevice,
    handle: Handle<RuntimeRenderTextureEntry>,
) -> GpuTextureId {
    let mut textures = world.remove_resource::<TextureStore>().unwrap();
    let mut targets = world.remove_resource::<RuntimeRenderTextureRegistry>().unwrap();
    let target = targets.ensure_gpu_target(handle, gpu, &mut textures).unwrap();
    gpu.write_texture(
        TexelCopyTextureInfo {
            texture: textures.texture(target.color_texture).unwrap(),
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        &vec![0; (CAPTURE_WIDTH * CAPTURE_HEIGHT * 8) as usize],
        BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(CAPTURE_WIDTH * 8),
            rows_per_image: Some(CAPTURE_HEIGHT),
        },
        Extent3d {
            width: CAPTURE_WIDTH,
            height: CAPTURE_HEIGHT,
            depth_or_array_layers: 1,
        },
    )
    .unwrap();
    world.insert_resource(textures);
    world.insert_resource(targets);
    target.color_texture
}

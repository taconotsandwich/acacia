use super::*;
use crate::test_helpers::try_init_gpu;

fn descriptor(label: &'static str) -> TextureDescriptor<'static> {
    TextureDescriptor {
        label,
        size: Extent3d {
            width: 64,
            height: 64,
            depth_or_array_layers: 1,
        },
        format: TextureFormat::Rgba8UnormSrgb,
        usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
    }
}

#[test]
fn create_texture_and_view() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut store = TextureStore::new();
    let handle = store.create(&gpu, &descriptor("test"));
    assert!(store.view(handle).is_ok());
}

#[test]
fn destroy_texture_stale_handle() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut store = TextureStore::new();
    let handle = store.create(&gpu, &descriptor("temp"));
    store.destroy(handle).unwrap();
    assert!(store.view(handle).is_err());
}

#[test]
fn release_keeps_external_texture_clones_alive() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut store = TextureStore::new();
    let handle = store.create(&gpu, &descriptor("shared"));
    let external = store.texture(handle).unwrap().clone();
    store.release(handle).unwrap();
    assert!(store.texture(handle).is_err());
    assert_eq!(external.width(), 64);
    assert_eq!(external.height(), 64);
    let _view = external.create_view(&TextureViewDescriptor::default());
}

#[test]
fn write_mip_rejects_out_of_range_level() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut store = TextureStore::new();
    let mut desc = descriptor("mips");
    desc.mip_level_count = 2;
    let handle = store.create(&gpu, &desc);
    let error = store
        .write_mip(
            &gpu,
            handle,
            2,
            &[255, 255, 255, 255],
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        )
        .unwrap_err();
    assert!(matches!(
        error,
        GpuError::InvalidTextureMip {
            level: 2,
            mip_count: 2
        }
    ));
}

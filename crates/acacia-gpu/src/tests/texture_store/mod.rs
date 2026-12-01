use super::*;
use crate::test_helpers::try_init_gpu;
use acacia_rhi::TextureDimension;

fn descriptor(label: &'static str) -> TextureDescriptor {
    TextureDescriptor::new(
        Extent3d {
            width: 64,
            height: 64,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        TextureFormat::Rgba8UnormSrgb,
        TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
    )
    .with_label(label)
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
fn imported_copy_only_texture_survives_release_and_readback() {
    let Some(gpu) = try_init_gpu() else { return };
    let size = Extent3d {
        width: 1,
        height: 1,
        depth_or_array_layers: 1,
    };
    let usage = TextureUsages::COPY_SRC | TextureUsages::COPY_DST;
    let external = gpu
        .create_texture(
            &TextureDescriptor::new(size, TextureDimension::D2, TextureFormat::Rgba8Unorm, usage)
                .with_label("imported readback"),
        )
        .unwrap();
    let mut store = TextureStore::new();
    let handle = store.import_external(&external, external.format(), size, 1);
    assert_eq!(store.usage(handle).unwrap(), usage);
    assert!(matches!(
        store.view(handle),
        Err(GpuError::Rhi(acacia_rhi::RhiError::UsageMismatch { .. }))
    ));
    let pixels = [10, 20, 30, 255];
    store
        .write(
            &gpu,
            handle,
            &pixels,
            BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            size,
        )
        .unwrap();
    store.release(handle).unwrap();
    assert!(store.texture(handle).is_err());
    assert_eq!(
        pollster::block_on(crate::read_texture_rgba8(&gpu, &external, 1, 1)),
        pixels,
    );
}

#[test]
fn write_mip_rejects_out_of_range_level() {
    let Some(gpu) = try_init_gpu() else { return };
    let mut store = TextureStore::new();
    let desc = descriptor("mips").with_mip_level_count(2);
    let handle = store.create(&gpu, &desc);
    let error = store
        .write_mip(
            &gpu,
            handle,
            2,
            &[255, 255, 255, 255],
            BufferDataLayout {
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
    assert!(matches!(error, GpuError::InvalidTextureMip { level: 2, mip_count: 2 }));
}

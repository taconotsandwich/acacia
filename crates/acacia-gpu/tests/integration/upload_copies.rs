//! A texture write copies the bytes it is handed once, into the backend's
//! staging, while it is called. It keeps no copy of them on the heap.

use acacia_benchmark_support::bytes_allocated_during;
use acacia_gpu::api::TexelCopyTextureInfo;
use acacia_gpu::{
    read_texture_rgba8, test_helpers::try_init_gpu, Extent3d, Origin3d, TexelCopyBufferLayout,
    TextureAspect, TextureDescriptor, TextureDimension, TextureFormat, TextureStore, TextureUsages,
};

#[test]
fn a_texture_write_copies_its_bytes_once_into_staging() {
    let Some(gpu) = try_init_gpu() else { return };
    let backend = gpu.backend().name.clone();
    // Rows of 1200 bytes, a stride no backend copies from as it is, so a
    // backend that repacks the rows has to repack them into staging.
    const WIDTH: u32 = 300;
    const HEIGHT: u32 = 200;
    let size = Extent3d {
        width: WIDTH,
        height: HEIGHT,
        depth_or_array_layers: 1,
    };
    let mut textures = TextureStore::new();
    let handle = textures.create(
        &gpu,
        &TextureDescriptor {
            label: "written once",
            size,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::COPY_SRC | TextureUsages::COPY_DST,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
        },
    );
    let texture = textures.texture(handle).expect("the written texture");
    let bytes: Vec<u8> = (0..(WIDTH * HEIGHT * 4) as usize)
        .map(|i| (i % 251) as u8)
        .collect();
    let write = || {
        gpu.write_texture(
            TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: Origin3d::default(),
                aspect: TextureAspect::All,
            },
            &bytes,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(WIDTH * 4),
                rows_per_image: Some(HEIGHT),
            },
            size,
        )
        .expect("write the texture");
    };
    // The first write may grow the backend's staging; the second reuses it.
    write();
    gpu.poll_wait().expect("finish the first write");

    let (_, allocated) = bytes_allocated_during(write);
    gpu.poll_wait().expect("finish the second write");

    assert!(
        allocated < bytes.len() / 4,
        "{backend}: writing {} bytes allocated {allocated} bytes on the heap",
        bytes.len()
    );
    let read = pollster::block_on(read_texture_rgba8(&gpu, texture, WIDTH, HEIGHT));
    assert!(
        read == bytes,
        "{backend}: the texture holds the bytes written"
    );
}

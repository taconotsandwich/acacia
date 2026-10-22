//! Integration test for `read_texture_rgba8`.
//!
//! Exercises the padded-copy + unpad path with a texture width that is NOT
//! 256-byte aligned (70 * 4 = 280 bytes/row, padded to 512), proving the
//! helper strips row padding correctly. Uses no render/material stack so the
//! `acacia-gpu` crate stays free of a render dependency cycle.
//!
//! Skips cleanly when no GPU adapter is available (headless CI); runs on Metal.

use acacia_gpu::api::TextureViewDescriptor;
use acacia_gpu::{
    read_texture_rgba8, read_texture_rgba8_into, test_helpers::try_init_gpu, Extent3d, GpuError,
    RuntimeTextureFormat, Tex2DRegistry, TexelCopyBufferLayout, TextureDescriptor,
    TextureDimension, TextureFormat, TextureStore, TextureUsages,
};

#[test]
fn read_texture_rgba8_strips_row_padding() {
    let Some(gpu) = try_init_gpu() else { return };

    // Width chosen so unpadded row bytes (280) are not a multiple of 256.
    const WIDTH: u32 = 70;
    const HEIGHT: u32 = 3;
    const PIXELS: usize = (WIDTH * HEIGHT) as usize;

    // Deterministic known pattern, 4 bytes per pixel.
    let mut pattern = Vec::with_capacity(PIXELS * 4);
    for i in 0..PIXELS {
        let base = (i % 250) as u8;
        pattern.push(base);
        pattern.push(base.wrapping_add(1));
        pattern.push(base.wrapping_add(2));
        pattern.push(255);
    }

    let mut textures = TextureStore::new();
    let handle = textures.create(
        &gpu,
        &TextureDescriptor {
            label: "readback_pattern",
            size: Extent3d {
                width: WIDTH,
                height: HEIGHT,
                depth_or_array_layers: 1,
            },
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::COPY_SRC | TextureUsages::COPY_DST,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
        },
    );

    assert_eq!(
        textures.texture(handle).unwrap().usage(),
        TextureUsages::COPY_SRC | TextureUsages::COPY_DST,
        "copy-only textures retain exactly the requested usage"
    );
    assert!(matches!(
        textures.view(handle),
        Err(GpuError::Rhi(acacia_rhi::RhiError::UsageMismatch { .. }))
    ));
    assert!(matches!(
        textures.create_texture_view(handle, &TextureViewDescriptor::default()),
        Err(GpuError::Rhi(acacia_rhi::RhiError::UsageMismatch { .. }))
    ));

    textures
        .write(
            &gpu,
            handle,
            &pattern,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(WIDTH * 4),
                rows_per_image: Some(HEIGHT),
            },
            Extent3d {
                width: WIDTH,
                height: HEIGHT,
                depth_or_array_layers: 1,
            },
        )
        .expect("write readback pattern");

    let texture = textures.texture(handle).unwrap();
    let result = pollster::block_on(read_texture_rgba8(&gpu, texture, WIDTH, HEIGHT));

    assert_eq!(
        result.len(),
        PIXELS * 4,
        "readback length must be tightly packed width*height*4"
    );
    assert_eq!(
        result, pattern,
        "readback bytes must exactly match the written pattern (no row padding)"
    );
}

#[test]
fn read_texture_rgba8_into_places_rows_at_the_destination_stride() {
    let Some(gpu) = try_init_gpu() else { return };
    const WIDTH: u32 = 70;
    const HEIGHT: u32 = 3;
    const ROW_BYTES: usize = WIDTH as usize * 4;

    let pattern: Vec<u8> = (0..ROW_BYTES * HEIGHT as usize)
        .map(|i| (i % 251) as u8)
        .collect();
    let mut textures = TextureStore::new();
    let handle = textures.create(
        &gpu,
        &TextureDescriptor {
            label: "strided_readback_pattern",
            size: Extent3d {
                width: WIDTH,
                height: HEIGHT,
                depth_or_array_layers: 1,
            },
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::COPY_SRC | TextureUsages::COPY_DST,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
        },
    );
    textures
        .write(
            &gpu,
            handle,
            &pattern,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(WIDTH * 4),
                rows_per_image: Some(HEIGHT),
            },
            Extent3d {
                width: WIDTH,
                height: HEIGHT,
                depth_or_array_layers: 1,
            },
        )
        .expect("write strided readback pattern");
    let texture = textures.texture(handle).unwrap();

    // 512 is the staging row pitch, so the rows land in one copy; 300 is not.
    for stride in [512, 300] {
        let mut out = vec![0xab; stride * HEIGHT as usize];
        pollster::block_on(read_texture_rgba8_into(
            &gpu, texture, WIDTH, HEIGHT, &mut out, stride,
        ))
        .expect("read texture into a strided destination");
        for (row, expected) in pattern.as_chunks::<ROW_BYTES>().0.iter().enumerate() {
            let start = row * stride;
            assert_eq!(&out[start..start + ROW_BYTES], expected, "stride {stride}");
        }
        if stride == 300 {
            for row in 0..HEIGHT as usize {
                let gap = row * stride + ROW_BYTES..(row + 1) * stride;
                assert!(out[gap].iter().all(|&byte| byte == 0xab), "row {row}");
            }
        }
    }

    let mut short = vec![0; ROW_BYTES * HEIGHT as usize - 1];
    assert!(matches!(
        pollster::block_on(read_texture_rgba8_into(
            &gpu, texture, WIDTH, HEIGHT, &mut short, ROW_BYTES,
        )),
        Err(GpuError::Command(_))
    ));
}

/// The `RGBA8Srgb` runtime-texture format (used by UI video surfaces so a
/// decoded sRGB frame samples correctly in the UI paint path) must allocate
/// an sRGB GPU texture, and its bytes must survive the CPU->GPU->CPU round trip
/// (sRGB-unorm stores bytes verbatim; the encoding only affects sampling).
#[test]
fn runtime_srgb_texture_allocates_srgb_and_roundtrips() {
    let Some(gpu) = try_init_gpu() else { return };

    const WIDTH: u32 = 4;
    const HEIGHT: u32 = 4;
    const PIXELS: usize = (WIDTH * HEIGHT) as usize;

    let mut registry = Tex2DRegistry::new();
    let mut textures = TextureStore::new();
    let handle = registry
        .create(WIDTH, HEIGHT, RuntimeTextureFormat::RGBA8Srgb)
        .expect("non-zero runtime texture");

    let mut pixels = Vec::with_capacity(PIXELS * 4);
    for i in 0..PIXELS {
        pixels.extend_from_slice(&[(i as u8).wrapping_mul(7), 30, 200, 255]);
    }
    assert!(
        registry.set_pixels(handle, &pixels),
        "set_pixels accepts a tight buffer"
    );

    let gpu_handle = registry
        .ensure_gpu_texture(handle, &gpu, &mut textures)
        .expect("gpu texture allocated");
    let texture = textures.texture(gpu_handle).unwrap();
    assert_eq!(
        texture.format(),
        TextureFormat::Rgba8UnormSrgb,
        "RGBA8Srgb runtime textures must back an sRGB GPU format"
    );

    let result = pollster::block_on(read_texture_rgba8(&gpu, texture, WIDTH, HEIGHT));
    assert_eq!(
        result, pixels,
        "sRGB-unorm stores bytes verbatim; readback must match the upload"
    );
}

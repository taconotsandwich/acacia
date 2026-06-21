//! Integration test for `read_texture_rgba8`.
//!
//! Exercises the padded-copy + unpad path with a texture width that is NOT
//! 256-byte aligned (70 * 4 = 280 bytes/row, padded to 512), proving the
//! helper strips row padding correctly. Uses no render/material stack so the
//! `acacia-gpu` crate stays free of a render dependency cycle.
//!
//! Skips cleanly when no GPU adapter is available (headless CI); runs on Metal.

use std::sync::OnceLock;

use acacia_gpu::{
    read_texture_rgba8, Extent3d, GpuDevice, GpuError, RuntimeTextureFormat, Tex2DRegistry,
    TextureDescriptor, TextureDimension, TextureFormat, TextureStore, TextureUsages,
};

// Mirrors the gpu_phase_gate teardown: a single shared device destroyed via an
// atexit handler that hard-exits, avoiding the intermittent SIGSEGV that wgpu
// device drop can trigger during normal process exit.
fn try_init_gpu() -> Option<&'static GpuDevice> {
    static GPU: OnceLock<Option<GpuDevice>> = OnceLock::new();
    GPU.get_or_init(|| match GpuDevice::new(None) {
        Ok(device) => {
            extern "C" {
                fn atexit(f: extern "C" fn()) -> std::ffi::c_int;
                fn _exit(status: std::ffi::c_int) -> !;
            }
            extern "C" fn destroy_gpu() {
                if let Some(Some(dev)) = GPU.get() {
                    dev.poll_and_destroy();
                }
                unsafe { _exit(0) }
            }
            unsafe {
                atexit(destroy_gpu);
            }
            Some(device)
        }
        Err(GpuError::NoAdapter) => {
            eprintln!("skipping GPU test: no adapter available");
            None
        }
        Err(e) => {
            eprintln!("skipping GPU test: {e}");
            None
        }
    })
    .as_ref()
}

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
        gpu,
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

    let texture = textures.texture(handle).unwrap();
    gpu.queue().write_texture(
        // NB: `texture` borrows `textures`; that's fine, we only read it here.
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &pattern,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(WIDTH * 4),
            rows_per_image: Some(HEIGHT),
        },
        Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
    );

    let result = read_texture_rgba8(gpu, texture, WIDTH, HEIGHT);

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

/// The `RGBA8Srgb` runtime-texture format (used by in-world video surfaces so a
/// decoded sRGB frame samples correctly as a material base color) must allocate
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
        .ensure_gpu_texture(handle, gpu, &mut textures)
        .expect("gpu texture allocated");
    let texture = textures.texture(gpu_handle).unwrap();
    assert_eq!(
        texture.format(),
        TextureFormat::Rgba8UnormSrgb,
        "RGBA8Srgb runtime textures must back an sRGB GPU format"
    );

    let result = read_texture_rgba8(gpu, texture, WIDTH, HEIGHT);
    assert_eq!(
        result, pixels,
        "sRGB-unorm stores bytes verbatim; readback must match the upload"
    );
}

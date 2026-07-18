//! Per-backend golden-image tests for the terrain GPU render paths.
//!
//! Spec the design notes §5 / §11 / §15. The §15 "verification boundary"
//! note historically claimed clipmap rendering "cannot be
//! deterministically tested in wgpu's software rasterizer". That holds
//! for a CPU fallback adapter, but on a real GPU (Metal here, Vulkan on
//! a Linux host) the GBuffer / shadow / debug passes render
//! deterministically and can be read back and asserted.
//!
//! ## Strategy
//!
//! Each test renders one terrain configuration to an offscreen target,
//! reads the pixels back, asserts a cheap **invariant** (the behavioural
//! gate), then commits a **golden PNG** via `insta::assert_binary_snapshot!`
//! (the regression gate). The golden locks the exact image; the invariant
//! keeps a wrong golden from being blessed silently.
//!
//! ## Per-backend goldens
//!
//! Raw GPU pixels differ across drivers (rasterization rules, float
//! precision, sRGB rounding), so each golden is keyed by the active
//! backend. A machine only authors its own backend's goldens;
//! [`backend_tag`] returns `None` for any other backend and the test
//! skips. No MoltenVK — it renders Vulkan→Metal and would not represent
//! native Vulkan output.
//!
//! The two backends use *different comparison strategies*:
//!
//! - **Metal**: byte-exact `insta::assert_binary_snapshot!`, stored as
//!   `src/snapshots/..._metal.snap.png`. Apple's driver is stable enough
//!   that an exact lock is practical.
//! - **Vulkan**: a tolerance-based image diff against a plain PNG in
//!   `goldens/..._vulkan.png` (see [`assert_image_golden_tolerant`]).
//!   Vulkan goldens are blessed on a real-Vulkan host; the tolerance lets
//!   them survive minor driver/version drift (e.g. Intel Mesa point
//!   releases) that a byte-exact lock would reject. Bless with
//!   `ACACIA_UPDATE_GOLDENS=1 cargo test -p acacia-terrain gpu_golden`.
//!
//! All tests self-skip when no hardware adapter is present (the same
//! `let Some(gpu) = .. else { return }` idiom used across the crate's GPU
//! tests), so a headless CI run stays green by skipping rather than
//! failing.

use acacia_core::AssetId;
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::{GlobalTransform3D, World};
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, PipelineCache, SamplerCache, TextureDescriptor,
    TextureHandle, TexturePool, TextureStore,
};
use acacia_image::Image;
use acacia_loader::Handle;
use acacia_render::camera::{Camera3D, CameraRenderType, Projection};
use acacia_render::feature::RenderFeature;
use acacia_render::graph::RenderGraph;
use acacia_render::target_settings::RenderTargetSettings;
use acacia_render::{CascadeData, ShadowState};
use glam::{UVec2, Vec2, Vec3};
use wgpu::TextureFormat;

use crate::components::{StreamingConfig, Terrain, TerrainTile, TileState};
use crate::data::{HeightmapFormat, TerrainData, TerrainTileData};
use crate::debug::{TerrainDebugSettings, TerrainRenderSettings};
use crate::gpu_storage::TerrainGpuStorage;
use crate::hole_mask::HoleMask;
use crate::layer::TerrainLayer;
use crate::render::{
    resources, TerrainDebugLodFeature, TerrainGBufferFeature, TerrainShadowFeature,
};
use crate::render_resources::TerrainRenderResources;
use crate::upload::{allocate_terrain_textures, TerrainGpuAllocation};
use crate::upload_system::upload_active_tiles_system;
use crate::view_buffer::prepare_terrain_view_uniform_system;

// ---------------------------------------------------------------------------
// GPU device + backend keying
// ---------------------------------------------------------------------------

/// Acquire a real GPU device, or `None` on a headless / CPU-only host.
fn try_gpu_device() -> Option<GpuDevice> {
    GpuDevice::new(None).ok()
}

/// Map the active wgpu backend to a golden-file tag. Returns `None` for
/// any backend we do not author goldens for, so the caller skips the
/// snapshot rather than committing a driver-specific image under the
/// wrong key.
fn backend_tag(gpu: &GpuDevice) -> Option<&'static str> {
    match gpu.adapter_info().backend {
        wgpu::Backend::Metal => Some("metal"),
        wgpu::Backend::Vulkan => Some("vulkan"),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// PNG encode + golden assertion
// ---------------------------------------------------------------------------

/// Encode an RGBA8 buffer to PNG bytes. Mirrors the encoder path used in
/// `acacia-image` (image 0.25 `PngEncoder` + `ExtendedColorType::Rgba8`).
fn encode_png(rgba8: &[u8], width: u32, height: u32) -> Vec<u8> {
    use image::codecs::png::PngEncoder;
    use image::{ExtendedColorType, ImageEncoder};
    let mut buf = Vec::new();
    let encoder = PngEncoder::new(std::io::Cursor::new(&mut buf));
    encoder
        .write_image(rgba8, width, height, ExtendedColorType::Rgba8)
        .expect("encode terrain golden png");
    buf
}

/// Assert a rendered RGBA8 image against this backend's golden.
///
/// Backends use different strategies (see the module docs): Metal locks the
/// exact bytes via insta; Vulkan does a tolerance-based diff against a plain
/// committed PNG so it tolerates minor driver drift.
fn assert_png_golden(name_base: &str, backend: &str, rgba8: &[u8], width: u32, height: u32) {
    match backend {
        "vulkan" => assert_image_golden_tolerant(name_base, backend, rgba8, width, height),
        // Metal (and any future byte-exact backend): one insta `.png` per
        // backend, e.g. `terrain_splat_metal.png`.
        _ => {
            let png = encode_png(rgba8, width, height);
            let name = format!("{name_base}_{backend}.png");
            insta::assert_binary_snapshot!(name.as_str(), png);
        }
    }
}

/// Allowed per-channel deviation between a freshly rendered Vulkan image and
/// its committed golden, on the 0–255 scale. Two complementary gates catch
/// both a uniform drift across the whole frame and a few badly-wrong pixels.
struct Tolerance {
    /// Max mean absolute per-channel difference over the whole image.
    mean_abs: f64,
    /// Per-channel difference above which a pixel counts as an outlier.
    hard_px: u8,
    /// Max fraction of pixels (of the total) allowed to be outliers.
    outlier_frac: f64,
}

impl Tolerance {
    /// Tolerance for a given test, keyed by golden base name so the test
    /// bodies stay free of comparison knobs. Gradient- and edge-heavy
    /// images (normals, triplanar blend seams, the depth silhouette, the
    /// hard-edged LOD bands) get a looser outlier budget than the flat
    /// solid-colour splats.
    fn for_test(name_base: &str) -> Self {
        match name_base {
            "terrain_displacement_ramp_normal"
            | "terrain_normals_flat"
            | "terrain_normals_precomputed_x"
            | "terrain_multi_ring_normal"
            | "terrain_triplanar"
            | "terrain_shadow_depth"
            | "terrain_debug_lod" => Self {
                mean_abs: 3.0,
                hard_px: 32,
                outlier_frac: 0.03,
            },
            // Flat solid-colour fills (splat / hole): expect near-exact.
            _ => Self {
                mean_abs: 2.0,
                hard_px: 24,
                outlier_frac: 0.01,
            },
        }
    }
}

/// Filesystem path of the Vulkan golden for `name_base`, under the crate's
/// `goldens/` directory (plain PNGs, so insta never manages them).
fn vulkan_golden_path(name_base: &str, backend: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("goldens")
        .join(format!("{name_base}_{backend}.png"))
}

/// Decode a PNG file to tightly-packed RGBA8 plus its dimensions.
fn decode_png(path: &std::path::Path) -> (Vec<u8>, u32, u32) {
    let img = image::open(path)
        .unwrap_or_else(|e| panic!("decode golden {}: {e}", path.display()))
        .to_rgba8();
    let (w, h) = img.dimensions();
    (img.into_raw(), w, h)
}

/// Per-channel difference stats between two equal-length RGBA8 buffers.
/// Returns `(mean_abs, max_abs, outlier_pixels)` where an outlier is any
/// pixel with at least one channel differing by more than `hard_px`.
fn image_diff_stats(a: &[u8], b: &[u8], hard_px: u8) -> (f64, u8, usize) {
    let mut sum: u64 = 0;
    let mut max: u8 = 0;
    let mut outliers = 0usize;
    for (pa, pb) in a.chunks_exact(4).zip(b.chunks_exact(4)) {
        let mut pixel_max = 0u8;
        for (ca, cb) in pa.iter().zip(pb.iter()) {
            let d = ca.abs_diff(*cb);
            sum += d as u64;
            pixel_max = pixel_max.max(d);
        }
        max = max.max(pixel_max);
        if pixel_max > hard_px {
            outliers += 1;
        }
    }
    let mean_abs = sum as f64 / a.len() as f64;
    (mean_abs, max, outliers)
}

/// Compare a rendered Vulkan image against its committed golden with a
/// tolerance, or (re)author the golden when `ACACIA_UPDATE_GOLDENS` is set.
///
/// On a mismatch the actual frame is written next to the golden as
/// `..._vulkan.actual.png` and the panic reports the measured margins.
fn assert_image_golden_tolerant(
    name_base: &str,
    backend: &str,
    rgba8: &[u8],
    width: u32,
    height: u32,
) {
    let path = vulkan_golden_path(name_base, backend);

    if std::env::var_os("ACACIA_UPDATE_GOLDENS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).expect("create goldens dir");
        std::fs::write(&path, encode_png(rgba8, width, height)).expect("write golden");
        eprintln!("blessed {}", path.display());
        return;
    }

    if !path.exists() {
        panic!(
            "missing Vulkan golden {}\n  run `ACACIA_UPDATE_GOLDENS=1 cargo test -p acacia-terrain gpu_golden` \
             on a real-Vulkan host to author it",
            path.display(),
        );
    }

    let (golden, gw, gh) = decode_png(&path);
    assert!(
        gw == width && gh == height,
        "golden {} is {gw}x{gh}, rendered {width}x{height}",
        path.display(),
    );

    let tol = Tolerance::for_test(name_base);
    let (mean_abs, max_abs, outliers) = image_diff_stats(rgba8, &golden, tol.hard_px);
    let total = (width * height) as usize;
    let outlier_frac = outliers as f64 / total as f64;

    if mean_abs > tol.mean_abs || outlier_frac > tol.outlier_frac {
        let actual = path.with_file_name(format!("{name_base}_{backend}.actual.png"));
        std::fs::write(&actual, encode_png(rgba8, width, height)).ok();
        panic!(
            "Vulkan golden mismatch for {name_base}:\n  \
             mean_abs {mean_abs:.3} (max {:.3}), outliers {outliers}/{total} = {:.4} \
             (max {:.4}), peak channel diff {max_abs}\n  \
             golden {}\n  actual written to {}",
            tol.mean_abs,
            outlier_frac,
            tol.outlier_frac,
            path.display(),
            actual.display(),
        );
    }
}

// ---------------------------------------------------------------------------
// Texture readback (256-byte row aligned)
// ---------------------------------------------------------------------------

/// Copy one mip-0 layer of an RGBA8 render target back to the CPU,
/// stripping the COPY_BYTES_PER_ROW_ALIGNMENT row padding. Unlike the
/// ad-hoc helper in `render.rs`, this is correct for any width, not just
/// 256-byte-aligned ones.
fn read_rgba8(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
    width: u32,
    height: u32,
) -> Vec<u8> {
    let unpadded = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded = unpadded.div_ceil(align) * align;
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("acacia.terrain.golden.rgba8_readback"),
        size: (padded * height) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let texture = textures.texture(handle).expect("readback texture exists");
    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("acacia.terrain.golden.rgba8_readback.encoder"),
        });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    gpu.submit(encoder.finish());

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("device poll");
    rx.recv().unwrap().unwrap();
    let mapped = slice.get_mapped_range();
    let mut out = vec![0u8; (unpadded * height) as usize];
    for row in 0..height as usize {
        let src = row * padded as usize;
        let dst = row * unpadded as usize;
        out[dst..dst + unpadded as usize].copy_from_slice(&mapped[src..src + unpadded as usize]);
    }
    drop(mapped);
    staging.unmap();
    out
}

/// Index the 4-byte RGBA pixel at `(x, y)` in a tightly-packed buffer.
fn pixel(buf: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let o = ((y * width + x) * 4) as usize;
    [buf[o], buf[o + 1], buf[o + 2], buf[o + 3]]
}

/// Index the 4-float RGBA pixel at `(x, y)` in a tightly-packed buffer.
fn pixel_f32(buf: &[f32], width: u32, x: u32, y: u32) -> [f32; 4] {
    let o = ((y * width + x) * 4) as usize;
    [buf[o], buf[o + 1], buf[o + 2], buf[o + 3]]
}

// ---------------------------------------------------------------------------
// World construction
// ---------------------------------------------------------------------------

mod rendering;
mod setup;

use rendering::{
    depth_to_rgba8, floats_to_rgba8, layer0_splatmap, render_debug_lod, render_gbuffer_albedo,
    render_gbuffer_normal, render_shadow_depth,
};
use setup::{normal_map_constant, ramp_heightmap, setup_world, SetupOpts};

#[path = "gpu_golden/tests.rs"]
mod tests;

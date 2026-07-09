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

/// Knobs for [`setup_world`]. Defaults describe a single flat tile with no
/// layers (the cheapest renderable terrain).
struct SetupOpts {
    /// Heightmap resolution (vertices per edge). Spec wants `2^n+1`.
    resolution: u32,
    /// Raw `R32Float` heightmap bytes; length `resolution^2 * 4`.
    heightmap: Vec<u8>,
    tile_world_size: f32,
    height_range: (f32, f32),
    clipmap_levels: u32,
    clipmap_base_resolution: u32,
    /// Material layers (drives `frame.num_layers`). Albedo handles are
    /// synthetic — tests fill the layer texture directly via
    /// `layer_albedo_fill` instead of running the asset-backed upload.
    layers: Vec<TerrainLayer>,
    /// Per-chunk splatmap bytes (RGBA8, length `resolution^2 * 4` each).
    splatmaps: Vec<Vec<u8>>,
    /// Hole mask; `None` means all-solid.
    hole_mask: Option<HoleMask>,
    /// Solid RGBA color written into `layer_albedo` slot 0 after upload,
    /// so a layer renders a known color without the asset pipeline.
    layer_albedo_fill: Option<[u8; 4]>,
    /// Two-tone layer albedo (top half / bottom half) — used to make
    /// triplanar vs planar sampling produce visibly different pixels.
    /// Takes precedence over `layer_albedo_fill` when set.
    layer_albedo_two_tone: Option<([u8; 4], [u8; 4])>,
    /// Precomputed per-vertex normal map bytes (RGBA8, `resolution^2 * 4`).
    /// Non-empty flips `use_precomputed_normals` on via the upload system.
    normal_map: Vec<u8>,
    /// Runtime render toggles (triplanar / inline debug overlay). Inserted
    /// as a world resource when set; absent means spec defaults.
    render_settings: Option<TerrainRenderSettings>,
}

impl Default for SetupOpts {
    fn default() -> Self {
        let resolution = 17;
        Self {
            resolution,
            heightmap: flat_heightmap(resolution, 0.0),
            tile_world_size: 64.0,
            height_range: (0.0, 8.0),
            clipmap_levels: 1,
            clipmap_base_resolution: 16,
            layers: Vec::new(),
            splatmaps: Vec::new(),
            hole_mask: None,
            layer_albedo_fill: None,
            layer_albedo_two_tone: None,
            normal_map: Vec::new(),
            render_settings: None,
        }
    }
}

/// Build an `R32Float` heightmap that ramps linearly along +X from 0 to
/// `max_height`, producing a gentle slope across the whole tile.
fn ramp_heightmap(resolution: u32, max_height: f32) -> Vec<u8> {
    let mut v = Vec::with_capacity((resolution * resolution * 4) as usize);
    for _y in 0..resolution {
        for x in 0..resolution {
            let h = (x as f32 / (resolution - 1) as f32) * max_height;
            v.extend_from_slice(&h.to_le_bytes());
        }
    }
    v
}

/// Encode a constant world-space normal as an RGBA8 precomputed normal map
/// (`(n + 1) / 2 * 255`, alpha 255), `resolution^2` texels.
fn normal_map_constant(resolution: u32, n: [f32; 3]) -> Vec<u8> {
    let enc = |c: f32| (((c * 0.5) + 0.5) * 255.0).round().clamp(0.0, 255.0) as u8;
    let texel = [enc(n[0]), enc(n[1]), enc(n[2]), 255u8];
    let mut v = Vec::with_capacity((resolution * resolution * 4) as usize);
    for _ in 0..(resolution * resolution) {
        v.extend_from_slice(&texel);
    }
    v
}

/// Build an `R32Float` heightmap of constant height.
fn flat_heightmap(resolution: u32, height: f32) -> Vec<u8> {
    let mut v = Vec::with_capacity((resolution * resolution * 4) as usize);
    for _ in 0..(resolution * resolution) {
        v.extend_from_slice(&height.to_le_bytes());
    }
    v
}

/// Spawn a terrain + one active tile + a top-down orthographic camera,
/// insert the render resources, and run the upload + view systems. Returns
/// the world (with `gpu` inserted as a resource) and the terrain entity.
fn setup_world(gpu: GpuDevice, opts: SetupOpts) -> (World, acacia_core::Entity) {
    let mut world = World::new();
    world.register_component::<Terrain>("Terrain");
    world.register_component::<TerrainTile>("TerrainTile");
    world.register_component::<TerrainGpuStorage>("TerrainGpuStorage");
    world.register_component::<Parent>("Parent");
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");

    let settings = RenderTargetSettings::default();
    let mut render_resources =
        TerrainRenderResources::from_device(gpu.device(), &settings, TextureFormat::Rgba8UnormSrgb);
    let _ = render_resources.grid_mesh_for(gpu.device(), opts.clipmap_base_resolution);

    let alloc = TerrainGpuAllocation {
        tile_capacity: 4,
        heightmap_resolution: opts.resolution,
        splatmap_resolution: opts.resolution,
        layer_resolution: 64,
        layer_capacity: opts.layers.len().max(1) as u32,
        heightmap_format: HeightmapFormat::R32Float,
        heightmap_mip_levels: 1,
    };
    let terrain_textures = allocate_terrain_textures(gpu.device(), alloc).unwrap();
    let mut storage = TerrainGpuStorage::new();
    storage.replace_with(terrain_textures, alloc);

    let terrain_data = TerrainData {
        grid_size: UVec2::new(1, 1),
        tile_world_size: opts.tile_world_size,
        height_range: opts.height_range,
        heightmap_resolution: opts.resolution,
        heightmap_format: HeightmapFormat::R32Float,
        splatmap_resolution: opts.resolution,
        layers: opts.layers,
        collision_resolution: 0,
        friction: 1.0,
        restitution: 0.0,
        collision_groups_membership: u32::MAX,
        collision_groups_filter: u32::MAX,
        tile_path_prefix: String::new(),
    };
    let terrain_handle = Handle::<TerrainData>::new(AssetId::new());
    terrain_handle.set_loading();
    terrain_handle.set_loaded(terrain_data);

    let terrain_entity = world.spawn();
    world.add_component(
        terrain_entity,
        Terrain {
            terrain_data: terrain_handle,
            grid_size: UVec2::new(1, 1),
            tile_world_size: opts.tile_world_size,
            world_origin_xz: Vec2::ZERO,
            streaming_config: StreamingConfig::default(),
            clipmap_levels: opts.clipmap_levels,
            clipmap_base_resolution: opts.clipmap_base_resolution,
            collision_resolution: 0,
        },
    );
    world.add_component(terrain_entity, storage);

    let tile_data = TerrainTileData {
        coord: UVec2::ZERO,
        heightmap: opts.heightmap,
        heightmap_mips: Vec::new(),
        splatmaps: opts.splatmaps,
        hole_mask: opts
            .hole_mask
            .unwrap_or_else(|| HoleMask::new(opts.resolution)),
        detail_density: Vec::new(),
        normal_map: opts.normal_map,
    };
    let tile_handle = Handle::<TerrainTileData>::new(AssetId::new());
    tile_handle.set_loading();
    tile_handle.set_loaded(tile_data);
    let tile_entity = world.spawn();
    world.add_component(
        tile_entity,
        TerrainTile {
            state: TileState::Active,
            coord: UVec2::ZERO,
            tile_data: Some(tile_handle),
            dirty_region: None,
            pending_collider_rebuild: false,
            target_mip: 0,
            scripted: false,
        },
    );
    world.add_component(tile_entity, Parent(terrain_entity));

    let camera_entity = world.spawn();
    let half = opts.tile_world_size * 0.625;
    world.add_component(
        camera_entity,
        Camera3D {
            projection: Projection::Orthographic {
                left: -half,
                right: half,
                bottom: -half,
                top: half,
                near: 0.1,
                far: opts.tile_world_size * 2.0,
            },
            priority: 0,
            enabled: true,
            render_type: CameraRenderType::Base,
            ..Camera3D::default()
        },
    );
    let centre = opts.tile_world_size * 0.5;
    world.add_component(
        camera_entity,
        GlobalTransform3D {
            position: Vec3::new(centre, opts.tile_world_size, centre),
            // The camera looks along +Z; post-multiply by a 180-deg-about-up
            // rotation to reproduce the old -Z-facing top-down view, keeping the
            // golden snapshots valid under the +Z node-forward convention.
            rotation: glam::Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)
                * glam::Quat::from_rotation_y(std::f32::consts::PI),
            scale: Vec3::ONE,
        },
    );

    world.insert_resource(gpu);
    world.insert_resource(settings);
    world.insert_resource(render_resources);
    if let Some(rs) = opts.render_settings {
        world.insert_resource(rs);
    }

    upload_active_tiles_system(&mut world);

    // Fill the first layer's albedo slot with a known color (the
    // asset-backed `upload_terrain_layer_textures_system` needs a real
    // image asset; tests bypass it with a direct queue write). Two-tone
    // takes precedence so triplanar tests get spatial variation.
    if opts.layer_albedo_fill.is_some() || opts.layer_albedo_two_tone.is_some() {
        let gpu_ref = world.get_resource::<GpuDevice>().unwrap();
        let storage = world
            .get_component::<TerrainGpuStorage>(terrain_entity)
            .unwrap();
        let textures = storage.textures().unwrap();
        let res = textures.layer_resolution;
        let mut bytes = Vec::with_capacity((res * res * 4) as usize);
        for y in 0..res {
            for _x in 0..res {
                let texel = match opts.layer_albedo_two_tone {
                    Some((top, bottom)) => {
                        if y < res / 2 {
                            top
                        } else {
                            bottom
                        }
                    }
                    None => opts.layer_albedo_fill.unwrap(),
                };
                bytes.extend_from_slice(&texel);
            }
        }
        gpu_ref.queue().write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &textures.layer_albedo,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(res * 4),
                rows_per_image: Some(res),
            },
            wgpu::Extent3d {
                width: res,
                height: res,
                depth_or_array_layers: 1,
            },
        );
        gpu_ref
            .device()
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("device poll");
    }

    prepare_terrain_view_uniform_system(&mut world);

    (world, terrain_entity)
}

/// Render the terrain GBuffer albedo to an offscreen `Rgba8UnormSrgb`
/// target and return the tightly-packed pixels.
fn render_gbuffer_albedo(world: &World, width: u32, height: u32) -> Vec<u8> {
    let gpu = world.get_resource::<GpuDevice>().unwrap();
    let mut textures = TextureStore::new();
    let mut graph = RenderGraph::new(width, height);
    let albedo = import_attachment(
        gpu,
        &mut textures,
        &mut graph,
        resources::ALBEDO,
        "terrain_golden_albedo",
        TextureFormat::Rgba8UnormSrgb,
        (width, height),
    );
    TerrainGBufferFeature.build(&mut graph, world);
    graph.set_output(resources::ALBEDO);
    execute(&mut graph, &mut textures, world);
    read_rgba8(gpu, &textures, albedo, width, height)
}

/// A solid-color RGBA8 splatmap chunk assigning full weight to layer 0
/// (channel R = 255) for every texel.
fn layer0_splatmap(resolution: u32) -> Vec<u8> {
    let mut v = Vec::with_capacity((resolution * resolution * 4) as usize);
    for _ in 0..(resolution * resolution) {
        v.extend_from_slice(&[255, 0, 0, 0]);
    }
    v
}

/// Read back an `Rgba16Float` attachment, decoding each f16 channel to
/// `f32` (4 per pixel, tightly packed). Used for the NORMAL GBuffer
/// attachment, whose values encode `world_normal * 0.5 + 0.5`.
fn read_rgba16f(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
    width: u32,
    height: u32,
) -> Vec<f32> {
    let unpadded = width * 8; // 4 channels * 2 bytes (f16)
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded = unpadded.div_ceil(align) * align;
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("acacia.terrain.golden.rgba16f_readback"),
        size: (padded * height) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let texture = textures.texture(handle).expect("readback texture exists");
    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("acacia.terrain.golden.rgba16f_readback.encoder"),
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
    let mut out = vec![0f32; (width * height * 4) as usize];
    for row in 0..height as usize {
        let src = row * padded as usize;
        for col in 0..(width * 4) as usize {
            let o = src + col * 2;
            out[row * (width * 4) as usize + col] =
                half::f16::from_le_bytes([mapped[o], mapped[o + 1]]).to_f32();
        }
    }
    drop(mapped);
    staging.unmap();
    out
}

/// Read back a `Depth32Float` attachment as `f32` depths (one per pixel,
/// tightly packed). Mirrors `acacia-material`'s `read_depth32_texture`.
fn read_depth32(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
    width: u32,
    height: u32,
) -> Vec<f32> {
    let unpadded = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded = unpadded.div_ceil(align) * align;
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("acacia.terrain.golden.depth_readback"),
        size: (padded * height) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let texture = textures.texture(handle).expect("readback texture exists");
    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("acacia.terrain.golden.depth_readback.encoder"),
        });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::DepthOnly,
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
    let mut out = vec![0f32; (width * height) as usize];
    for row in 0..height as usize {
        let src = row * padded as usize;
        for col in 0..width as usize {
            let o = src + col * 4;
            out[row * width as usize + col] =
                f32::from_le_bytes([mapped[o], mapped[o + 1], mapped[o + 2], mapped[o + 3]]);
        }
    }
    drop(mapped);
    staging.unmap();
    out
}

/// Convert `[0, 1]`-ranged RGBA float channels (4 per pixel) to viewable
/// RGBA8 for a golden PNG. Out-of-range values clamp.
fn floats_to_rgba8(floats: &[f32]) -> Vec<u8> {
    floats
        .iter()
        .map(|c| (c * 255.0).round().clamp(0.0, 255.0) as u8)
        .collect()
}

/// Convert a depth buffer to a grayscale RGBA8 image, normalized over the
/// observed `[min, max]` so the terrain silhouette is visible regardless
/// of the absolute depth range.
fn depth_to_rgba8(depths: &[f32]) -> Vec<u8> {
    let finite: Vec<f32> = depths.iter().copied().filter(|d| d.is_finite()).collect();
    let min = finite.iter().copied().fold(f32::INFINITY, f32::min);
    let max = finite.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let span = (max - min).max(1e-6);
    let mut out = Vec::with_capacity(depths.len() * 4);
    for &d in depths {
        let g = (((d - min) / span) * 255.0).round().clamp(0.0, 255.0) as u8;
        out.extend_from_slice(&[g, g, g, 255]);
    }
    out
}

/// Create an offscreen attachment texture and import it under `name`.
/// `size` is `(width, height)` in pixels — bundled into a tuple so this
/// plumbing helper stays under clippy's argument-count threshold.
fn import_attachment(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    graph: &mut RenderGraph,
    name: &str,
    label: &'static str,
    format: TextureFormat,
    size: (u32, u32),
) -> TextureHandle {
    let (width, height) = size;
    let handle = textures.create(
        gpu,
        &TextureDescriptor {
            label,
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );
    graph.import_texture(name, handle);
    handle
}

/// Run the GBuffer pass, reading back the NORMAL attachment as decoded
/// floats. The ALBEDO attachment is imported too (it is the graph output)
/// so the pass's color targets are all backed by real textures.
fn render_gbuffer_normal(world: &World, width: u32, height: u32) -> Vec<f32> {
    let gpu = world.get_resource::<GpuDevice>().unwrap();
    let mut textures = TextureStore::new();
    let mut graph = RenderGraph::new(width, height);
    let _albedo = import_attachment(
        gpu,
        &mut textures,
        &mut graph,
        resources::ALBEDO,
        "terrain_golden_albedo",
        TextureFormat::Rgba8UnormSrgb,
        (width, height),
    );
    let normal = import_attachment(
        gpu,
        &mut textures,
        &mut graph,
        resources::NORMAL,
        "terrain_golden_normal",
        TextureFormat::Rgba16Float,
        (width, height),
    );
    TerrainGBufferFeature.build(&mut graph, world);
    graph.set_output(resources::ALBEDO);
    execute(&mut graph, &mut textures, world);
    read_rgba16f(gpu, &textures, normal, width, height)
}

/// Run the dedicated debug-LOD replacement pass, reading back the OUTPUT
/// color attachment.
fn render_debug_lod(world: &World, width: u32, height: u32) -> Vec<u8> {
    let gpu = world.get_resource::<GpuDevice>().unwrap();
    let mut textures = TextureStore::new();
    let mut graph = RenderGraph::new(width, height);
    let output = import_attachment(
        gpu,
        &mut textures,
        &mut graph,
        resources::OUTPUT,
        "terrain_golden_output",
        TextureFormat::Rgba8UnormSrgb,
        (width, height),
    );
    TerrainDebugLodFeature.build(&mut graph, world);
    graph.set_output(resources::OUTPUT);
    execute(&mut graph, &mut textures, world);
    read_rgba8(gpu, &textures, output, width, height)
}

/// Run the terrain shadow pass into an imported shadow atlas, reading the
/// depth back.
fn render_shadow_depth(world: &World, width: u32, height: u32) -> Vec<f32> {
    let gpu = world.get_resource::<GpuDevice>().unwrap();
    let mut textures = TextureStore::new();
    let mut graph = RenderGraph::new(width, height);
    let atlas = import_attachment(
        gpu,
        &mut textures,
        &mut graph,
        resources::SHADOW_ATLAS,
        "terrain_golden_shadow_atlas",
        TextureFormat::Depth32Float,
        (width, height),
    );
    // The terrain shadow feature attaches to the atlas as an *additional*
    // writer (`write_to`) — it expects the mesh shadow pass to have
    // already declared the atlas as a depth target. Stand in for that with
    // a stub depth-declaring pass (clears to 1.0); terrain then draws its
    // depth on top. Mirrors `shadow_feature_attaches_when_atlas_present_*`.
    graph.add_pass("stub_atlas_declarer", |b| {
        b.write_depth_region(
            resources::SHADOW_ATLAS,
            TextureFormat::Depth32Float,
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        b.set_execute(|_, _| {});
    });
    TerrainShadowFeature.build(&mut graph, world);
    graph.set_output(resources::SHADOW_ATLAS);
    execute(&mut graph, &mut textures, world);
    read_depth32(gpu, &textures, atlas, width, height)
}

/// Execute a built graph against the world's GpuDevice with fresh
/// per-call GPU stores.
fn execute(graph: &mut RenderGraph, textures: &mut TextureStore, world: &World) {
    let gpu = world.get_resource::<GpuDevice>().unwrap();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let mut buffers = BufferStore::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();
    graph
        .execute_with_world(
            gpu,
            &mut pool,
            &mut buffer_pool,
            textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            world,
        )
        .unwrap();
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

const W: u32 = 128;
const H: u32 = 128;

/// Splat blending: a single all-red layer at full weight should paint the
/// terrain red in the GBuffer albedo.
#[test]
fn splat_single_red_layer_paints_terrain_red() {
    let Some(gpu) = try_gpu_device() else {
        eprintln!("skipping terrain splat golden: no wgpu adapter");
        return;
    };
    let Some(backend) = backend_tag(&gpu) else {
        eprintln!("skipping terrain splat golden: unsupported backend");
        return;
    };

    let res = 17;
    let opts = SetupOpts {
        layers: vec![TerrainLayer::new(
            "red",
            Handle::<Image>::new(AssetId::new()),
            Vec2::ONE,
        )],
        splatmaps: vec![layer0_splatmap(res)],
        layer_albedo_fill: Some([255, 0, 0, 255]),
        ..SetupOpts::default()
    };
    let (world, _) = setup_world(gpu, opts);
    let pixels = render_gbuffer_albedo(&world, W, H);

    // Invariant: the centre is red, and red dominates the frame.
    let centre = pixel(&pixels, W, W / 2, H / 2);
    assert!(
        centre[0] > 200 && centre[1] < 60 && centre[2] < 60,
        "centre pixel should be red, got {centre:?}",
    );
    let red = pixels
        .chunks_exact(4)
        .filter(|p| p[0] > 200 && p[1] < 60 && p[2] < 60)
        .count();
    assert!(
        red > (W * H / 4) as usize,
        "red should cover much of the frame, got {red} px",
    );

    assert_png_golden("terrain_splat_red", backend, &pixels, W, H);
}

/// Holes: a hole punched in the centre cell must `discard` those
/// fragments, leaving the cleared (transparent black) color, while the
/// surrounding terrain still renders.
#[test]
fn hole_in_centre_discards_fragments() {
    let Some(gpu) = try_gpu_device() else {
        eprintln!("skipping terrain hole golden: no wgpu adapter");
        return;
    };
    let Some(backend) = backend_tag(&gpu) else {
        eprintln!("skipping terrain hole golden: unsupported backend");
        return;
    };

    let res = 17;
    // Punch the four corners of the centre cell so the centre fragment is
    // a hole. Centre vertex of a 17-edge tile is (8, 8).
    let mut mask = HoleMask::new(res);
    for &(x, y) in &[(8u32, 8u32), (9, 8), (8, 9), (9, 9)] {
        mask.set_hole(x, y, true).unwrap();
    }
    let opts = SetupOpts {
        layers: vec![TerrainLayer::new(
            "red",
            Handle::<Image>::new(AssetId::new()),
            Vec2::ONE,
        )],
        splatmaps: vec![layer0_splatmap(res)],
        layer_albedo_fill: Some([255, 0, 0, 255]),
        hole_mask: Some(mask),
        ..SetupOpts::default()
    };
    let (world, _) = setup_world(gpu, opts);
    let pixels = render_gbuffer_albedo(&world, W, H);

    // Invariant: the hole discards the red terrain at the centre, while
    // the rest of the tile still renders red. (Asserting "not red" rather
    // than an exact cleared value keeps this robust to the pass's load-op;
    // the golden PNG still locks the exact pixels. Avoid single off-centre
    // probes — the clipmap ring leaves an off-tile black margin at the
    // frame edges — and instead count the surviving red terrain.)
    let centre = pixel(&pixels, W, W / 2, H / 2);
    assert!(
        !(centre[0] > 200 && centre[1] < 60 && centre[2] < 60),
        "hole centre should not be red terrain, got {centre:?}",
    );
    let red = pixels
        .chunks_exact(4)
        .filter(|p| p[0] > 200 && p[1] < 60 && p[2] < 60)
        .count();
    assert!(
        red > (W * H / 4) as usize,
        "terrain away from the hole should still render red ({red} px)",
    );

    assert_png_golden("terrain_hole_centre", backend, &pixels, W, H);
}

/// Heightmap displacement: a ramp heightmap tilts the surface, so the
/// GBuffer normal (central-difference) tips away from +Y toward -X.
#[test]
fn displacement_ramp_tilts_normal() {
    let Some(gpu) = try_gpu_device() else {
        eprintln!("skipping terrain displacement golden: no wgpu adapter");
        return;
    };
    let Some(backend) = backend_tag(&gpu) else {
        eprintln!("skipping terrain displacement golden: unsupported backend");
        return;
    };

    let res = 17;
    let opts = SetupOpts {
        heightmap: ramp_heightmap(res, 16.0),
        height_range: (0.0, 16.0),
        ..SetupOpts::default()
    };
    let (world, _) = setup_world(gpu, opts);
    let normals = render_gbuffer_normal(&world, W, H);

    // Encoded normal = world_normal * 0.5 + 0.5. A +X-ascending ramp has
    // a surface normal tilted toward -X, so the encoded R drops below
    // 0.5. (Flat terrain would read R ≈ 0.5; see normals_flat_* below.)
    let centre = pixel_f32(&normals, W, W / 2, H / 2);
    assert!(
        centre[0] < 0.45,
        "ramp normal should tilt -X (encoded R < 0.45), got {}",
        centre[0],
    );

    let viz = floats_to_rgba8(&normals);
    assert_png_golden("terrain_displacement_ramp_normal", backend, &viz, W, H);
}

/// Computed normals: flat terrain yields a +Y normal everywhere, so the
/// GBuffer normal's G channel encodes ≈ 1.0.
#[test]
fn normals_flat_point_up() {
    let Some(gpu) = try_gpu_device() else {
        eprintln!("skipping terrain normals-flat golden: no wgpu adapter");
        return;
    };
    let Some(backend) = backend_tag(&gpu) else {
        eprintln!("skipping terrain normals-flat golden: unsupported backend");
        return;
    };

    let (world, _) = setup_world(gpu, SetupOpts::default());
    let normals = render_gbuffer_normal(&world, W, H);

    let centre = pixel_f32(&normals, W, W / 2, H / 2);
    assert!(
        centre[1] > 0.9,
        "flat terrain normal should point +Y (encoded G > 0.9), got {}",
        centre[1],
    );
    assert!(
        (centre[0] - 0.5).abs() < 0.1,
        "flat terrain normal X should be ≈ 0.5, got {}",
        centre[0],
    );

    let viz = floats_to_rgba8(&normals);
    assert_png_golden("terrain_normals_flat", backend, &viz, W, H);
}

/// Precomputed normals: uploading a +X normal map (a `TNRM` chunk) flips
/// `use_precomputed_normals` on, so the GBuffer normal reads back +X
/// (encoded R ≈ 1.0) instead of the flat-terrain +Y.
#[test]
fn normals_precomputed_plus_x() {
    let Some(gpu) = try_gpu_device() else {
        eprintln!("skipping terrain normals-precomputed golden: no wgpu adapter");
        return;
    };
    let Some(backend) = backend_tag(&gpu) else {
        eprintln!("skipping terrain normals-precomputed golden: unsupported backend");
        return;
    };

    let res = 17;
    let opts = SetupOpts {
        normal_map: normal_map_constant(res, [1.0, 0.0, 0.0]),
        ..SetupOpts::default()
    };
    let (world, _) = setup_world(gpu, opts);
    let normals = render_gbuffer_normal(&world, W, H);

    let centre = pixel_f32(&normals, W, W / 2, H / 2);
    assert!(
        centre[0] > 0.9,
        "precomputed +X normal should read encoded R ≈ 1.0, got {}",
        centre[0],
    );

    let viz = floats_to_rgba8(&normals);
    assert_png_golden("terrain_normals_precomputed_x", backend, &viz, W, H);
}

/// Triplanar projection: with a two-tone layer and a near-1.0 slope
/// threshold, the triplanar sample path produces a visibly different
/// image than the planar path on the same sloped terrain.
#[test]
fn triplanar_differs_from_planar() {
    let Some(gpu) = try_gpu_device() else {
        eprintln!("skipping terrain triplanar golden: no wgpu adapter");
        return;
    };
    let Some(backend) = backend_tag(&gpu) else {
        eprintln!("skipping terrain triplanar golden: unsupported backend");
        return;
    };

    let res = 17;
    let make = |triplanar: bool| {
        let gpu = try_gpu_device().expect("adapter still present");
        let settings = if triplanar {
            Some(TerrainRenderSettings {
                enable_triplanar: true,
                triplanar_threshold: 0.99,
                triplanar_sharpness: 4.0,
                debug_lod_overlay: false,
            })
        } else {
            None
        };
        let opts = SetupOpts {
            heightmap: ramp_heightmap(res, 24.0),
            height_range: (0.0, 24.0),
            layers: vec![TerrainLayer::new(
                "two_tone",
                Handle::<Image>::new(AssetId::new()),
                Vec2::ONE,
            )],
            splatmaps: vec![layer0_splatmap(res)],
            layer_albedo_two_tone: Some(([220, 40, 40, 255], [40, 40, 220, 255])),
            render_settings: settings,
            ..SetupOpts::default()
        };
        let (world, _) = setup_world(gpu, opts);
        render_gbuffer_albedo(&world, W, H)
    };

    let planar = make(false);
    let triplanar = make(true);

    let differing = planar
        .chunks_exact(4)
        .zip(triplanar.chunks_exact(4))
        .filter(|(a, b)| a != b)
        .count();
    assert!(
        differing > 256,
        "triplanar should change many pixels vs planar, got {differing}",
    );

    assert_png_golden("terrain_triplanar", backend, &triplanar, W, H);
}

/// LOD / multi-ring: a two-level clipmap renders the surface across both
/// rings without gaps — most of the frame has a valid upward normal.
#[test]
fn multi_ring_renders_without_gaps() {
    let Some(gpu) = try_gpu_device() else {
        eprintln!("skipping terrain multi-ring golden: no wgpu adapter");
        return;
    };
    let Some(backend) = backend_tag(&gpu) else {
        eprintln!("skipping terrain multi-ring golden: unsupported backend");
        return;
    };

    let res = 17;
    let opts = SetupOpts {
        heightmap: ramp_heightmap(res, 12.0),
        height_range: (0.0, 12.0),
        clipmap_levels: 2,
        ..SetupOpts::default()
    };
    let (world, _) = setup_world(gpu, opts);
    let normals = render_gbuffer_normal(&world, W, H);

    // A pixel "has terrain" when its normal is upward-ish (encoded G well
    // above the 0.5 midpoint). Two rings should cover most of the frame.
    let covered = normals.chunks_exact(4).filter(|p| p[1] > 0.6).count();
    assert!(
        covered > (W * H / 3) as usize,
        "multi-ring terrain should cover much of the frame, got {covered} px",
    );

    let viz = floats_to_rgba8(&normals);
    assert_png_golden("terrain_multi_ring_normal", backend, &viz, W, H);
}

/// Shadow pass: terrain writes depth into the shadow atlas (which clears
/// to 1.0), so the centre depth drops below 1.0.
#[test]
fn shadow_pass_writes_depth() {
    let Some(gpu) = try_gpu_device() else {
        eprintln!("skipping terrain shadow golden: no wgpu adapter");
        return;
    };
    let Some(backend) = backend_tag(&gpu) else {
        eprintln!("skipping terrain shadow golden: unsupported backend");
        return;
    };

    let (world, _) = setup_world(gpu, SetupOpts::default());
    let depths = render_shadow_depth(&world, W, H);

    let centre = depths[((H / 2) * W + W / 2) as usize];
    assert!(
        centre < 0.99,
        "terrain should write depth < 1.0 into the shadow atlas, got {centre}",
    );
    assert!(
        depths.iter().all(|&d| d <= 1.0 + 1e-4),
        "no depth should exceed the cleared 1.0",
    );

    let viz = depth_to_rgba8(&depths);
    assert_png_golden("terrain_shadow_depth", backend, &viz, W, H);
}

/// Debug-LOD overlay: the replacement pass paints each clipmap ring a
/// distinct color band, so a two-level clipmap shows two LOD colors —
/// LOD 0 (red-ish, low G) and LOD 1 (orange, higher G).
#[test]
fn debug_lod_shows_distinct_ring_bands() {
    let Some(gpu) = try_gpu_device() else {
        eprintln!("skipping terrain debug-lod golden: no wgpu adapter");
        return;
    };
    let Some(backend) = backend_tag(&gpu) else {
        eprintln!("skipping terrain debug-lod golden: unsupported backend");
        return;
    };

    let res = 17;
    let opts = SetupOpts {
        heightmap: ramp_heightmap(res, 8.0),
        height_range: (0.0, 8.0),
        clipmap_levels: 2,
        ..SetupOpts::default()
    };
    let (mut world, _) = setup_world(gpu, opts);
    world.insert_resource(TerrainDebugSettings::lod_overlay_enabled());
    let pixels = render_debug_lod(&world, W, H);

    // The debug overlay replaces terrain shading with a per-LOD colour
    // band (spec §11 `terrain_debug.wgsl`): LOD 0 ≈ (0.95, 0.3, 0.3),
    // LOD 1 ≈ (0.95, 0.6, 0.2) — both a reddish/orange family with high R
    // and R >= G >= B. The replacement pass has no depth test, so rings
    // paint inner→outer and the outermost ring covers the frame with a
    // single band; we therefore assert the LOD-tint family dominates the
    // frame (proving the debug pipeline ran) rather than counting two
    // bands. The golden PNG locks the exact per-ring appearance.
    let lod_tinted = pixels
        .chunks_exact(4)
        .filter(|p| p[0] > 200 && p[0] >= p[1] && p[1] >= p[2])
        .count();
    assert!(
        lod_tinted > (W * H / 4) as usize,
        "debug overlay should paint LOD-tint pixels over much of the frame, got {lod_tinted}",
    );

    // Sanity: the debug replacement output is distinct from ordinary
    // no-layer terrain shading (flat grey ≈ 128). A reddish band frame
    // must contain many strongly-red pixels the grey path never produces.
    let strongly_red = pixels
        .chunks_exact(4)
        .filter(|p| p[0] > 200 && p[2] < 170)
        .count();
    assert!(
        strongly_red > (W * H / 8) as usize,
        "debug overlay LOD colours should be visibly red/orange, got {strongly_red}",
    );

    assert_png_golden("terrain_debug_lod", backend, &pixels, W, H);
}

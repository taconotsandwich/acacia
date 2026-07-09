//! Headless Tiled `.tmx` / `.tmj` → PNG rasteriser using acacia's real
//! tilemap render pipeline.
//!
//! A generic engine dev tool (think `tmxrasterizer`, but driven by acacia's
//! own renderer). Given a Tiled map file and an output path, it:
//!
//! 1. Parses the map with the engine's Tiled parser
//!    (`acacia_import::tiled_map`).
//! 2. Decodes each embedded tileset image with the `image` crate and uploads
//!    it to a GPU texture via `TextureStore`.
//! 3. Hand-builds a runtime `Tileset` (one `TileDef` per tile cell) and one
//!    `Tilemap` entity per (tile-layer × tileset) slice — mirroring the
//!    importer's multi-tileset dispatch and Y-up row reversal.
//! 4. Drives one `App` frame (atlas upload + frame prep) and executes the
//!    tilemap render feature into an offscreen `Rgba8UnormSrgb` target sized
//!    `map_w*tile_w` × `map_h*tile_h`.
//! 5. Reads the framebuffer back to RGBA8 and writes a PNG.
//!
//! Usage:
//!
//! ```text
//! cargo run --example render_tmx -- <input.tmx|.tmj> <output.png>
//! ```
//!
//! Nothing in this file is game-specific; the map path and output path are CLI
//! arguments.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use acacia_app::{App, Plugin};
use acacia_core::AssetId;
use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};
use acacia_gpu::{BindGroupStore, BufferStore, PipelineCache, SamplerCache, TexturePool};
use acacia_gpu::{GpuDevice, TextureDescriptor, TextureDimension, TextureHandle, TextureStore};
use acacia_import::tiled_map::{self, EmbeddedTileset, Layer, TiledMap, TilesetRef};
use acacia_loader::Handle;
use acacia_render::feature::RenderFeature;
use acacia_render::graph::RenderGraph;
use acacia_render::target_settings::RenderTargetSettings;
use acacia_render::RenderPipeline;
use acacia_render2d::{
    AlphaMode, Camera2D, FilterMode, PixelsPerUnit, Rect2, ScreenSize, SpritePlugin,
    SpriteRenderPlugin, TextureAtlas,
};
use acacia_tilemap::{
    tile_data::EMPTY_TILE, TileData, TileDef, Tilemap, TilemapPlugin, TilemapRenderFeature,
    TilemapRenderPlugin, Tileset,
};
use glam::{UVec2, Vec2};

/// We render at 1 texel == 1 device pixel. With `ppu == tile_size_px`, one
/// tile spans exactly one world unit, so the full map in world space is
/// `map_w × map_h` units and the framebuffer is `map_w*tile_w × map_h*tile_h`
/// pixels.
const TARGET_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let (Some(input), Some(output)) = (args.next(), args.next()) else {
        eprintln!("usage: render_tmx <input.tmx|.tmj> <output.png>");
        return ExitCode::FAILURE;
    };

    match run(Path::new(&input), Path::new(&output)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("render_tmx: {err}");
            ExitCode::FAILURE
        }
    }
}

/// One embedded tileset resolved to a GPU-ready runtime `Tileset` plus the
/// `firstgid`/`tile_count` needed to partition layer GIDs.
struct ResolvedTileset {
    first_gid: u32,
    tile_count: u32,
    /// Loaded handle with `gpu_texture` populated on its atlas.
    tileset: Handle<Tileset>,
}

fn run(input: &Path, output: &Path) -> Result<(), String> {
    // --- Parse the map (engine's own Tiled parser) -------------------------
    let text = std::fs::read_to_string(input)
        .map_err(|e| format!("failed to read '{}': {e}", input.display()))?;
    let map: TiledMap =
        tiled_map::from_str(&text).map_err(|e| format!("failed to parse Tiled map: {e}"))?;

    if map.infinite {
        return Err("infinite maps are not supported".to_string());
    }
    if map.width == 0 || map.height == 0 || map.tile_width == 0 || map.tile_height == 0 {
        return Err("map has zero width/height/tile size".to_string());
    }

    let target_w = map.width * map.tile_width;
    let target_h = map.height * map.tile_height;
    let ppu = map.tile_width as f32; // 1 tile == 1 world unit on the X axis.

    let source_dir = input.parent().unwrap_or(Path::new("."));

    // --- Headless GPU device ----------------------------------------------
    let gpu =
        GpuDevice::new(None).map_err(|e| format!("no wgpu adapter / device init failed: {e:?}"))?;

    let max_dim = gpu.device().limits().max_texture_dimension_2d;
    if target_w > max_dim || target_h > max_dim {
        return Err(format!(
            "map render size {target_w}x{target_h} exceeds GPU max_texture_dimension_2d={max_dim}"
        ));
    }

    let mut textures = TextureStore::new();

    // --- Offscreen color target -------------------------------------------
    let color_target = textures.create(
        &gpu,
        &TextureDescriptor {
            label: "render_tmx_output",
            size: wgpu::Extent3d {
                width: target_w,
                height: target_h,
                depth_or_array_layers: 1,
            },
            format: TARGET_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
        },
    );

    // Explicitly clear to opaque black so the LoadOp::Load tilemap pass starts
    // from a known background (the regions no tile covers stay black).
    let clear: Vec<u8> = (0..target_w * target_h)
        .flat_map(|_| [0u8, 0, 0, 255])
        .collect();
    textures
        .write(
            &gpu,
            color_target,
            &clear,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(target_w * 4),
                rows_per_image: Some(target_h),
            },
            wgpu::Extent3d {
                width: target_w,
                height: target_h,
                depth_or_array_layers: 1,
            },
        )
        .map_err(|e| format!("clear target: {e:?}"))?;

    // --- Resolve embedded tilesets to GPU-ready runtime Tilesets ----------
    let mut resolved: Vec<ResolvedTileset> = Vec::new();
    for ts_ref in &map.tilesets {
        match ts_ref {
            TilesetRef::Embedded { first_gid, tileset } => {
                let handle = build_runtime_tileset(&gpu, &mut textures, source_dir, tileset)?;
                resolved.push(ResolvedTileset {
                    first_gid: *first_gid,
                    tile_count: tileset.tile_count,
                    tileset: handle,
                });
            }
            TilesetRef::External { first_gid, source } => {
                // External tilesets are not parsed here (matches the importer's
                // current limitation). GIDs from them render as empty.
                eprintln!(
                    "render_tmx: warning: external tileset '{source}' (firstgid={first_gid}) \
                     is not supported; its tiles will render empty"
                );
            }
        }
    }
    if resolved.is_empty() {
        return Err("no embedded tilesets resolved; nothing to render".to_string());
    }

    // --- App + plugins ----------------------------------------------------
    let mut app = App::new();
    app.add_resource(gpu);
    app.add_resource(RenderTargetSettings {
        hdr_format: TARGET_FORMAT,
        sample_count: 1,
        ..Default::default()
    });
    app.add_resource(ScreenSize {
        width: target_w,
        height: target_h,
    });
    app.add_resource(PixelsPerUnit(ppu));
    app.add_resource(RenderPipeline::new());

    SpritePlugin.build(&mut app);
    SpriteRenderPlugin.build(&mut app);
    TilemapPlugin.build(&mut app);
    TilemapRenderPlugin.build(&mut app);

    // Camera centred on the map so the whole grid is in view. The grid spans
    // world [0, map_w] × [0, map_h] (origin at the tilemap entity's position,
    // which we leave at the world origin), so the camera sits at the centre.
    let cam = app.world.spawn();
    let center = Vec2::new(map.width as f32 / 2.0, map.height as f32 / 2.0);
    app.world.add_component(cam, Camera2D::default());
    // The camera position must live on `LocalTransform2D`: `App::run_once`
    // runs `propagate_transforms_2d`, which overwrites `GlobalTransform2D`
    // from the (dirty) local transform. Setting only the global here would be
    // clobbered back to the origin, leaving the camera viewing just the
    // lower-left quadrant of the map.
    app.world.add_component(
        cam,
        LocalTransform2D {
            position: center,
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );
    app.world.add_component(
        cam,
        GlobalTransform2D {
            position: center,
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );

    // --- One Tilemap entity per (tile-layer × tileset) slice --------------
    //
    // A single Tiled tile layer can reference GIDs from several tilesets. For
    // each (layer, tileset) pair with at least one in-range cell we emit a
    // Tilemap whose `tiles` carry the tileset-local ids. Layers are drawn back
    // to front via ascending `sort_order`.
    let mut sort_order: i16 = 0;
    let mut spawned_layers = 0usize;
    for layer in &map.layers {
        let Layer::Tile(tile_layer) = layer else {
            continue;
        };
        let size = UVec2::new(tile_layer.width, tile_layer.height);

        for ts in &resolved {
            let Some(tiles) = partition_layer_for_tileset(
                &tile_layer.data,
                tile_layer.width,
                tile_layer.height,
                ts.first_gid,
                ts.tile_count,
            ) else {
                continue; // No cells from this layer land in this tileset.
            };

            let tile_data_handle = Handle::<TileData>::new(AssetId::new());
            tile_data_handle.set_loading();
            tile_data_handle.set_loaded(TileData {
                tiles: tiles.clone(),
            });

            let tilemap = Tilemap::with_tiles(
                ts.tileset.clone(),
                tile_data_handle,
                size,
                0,
                sort_order,
                tiles,
            )
            .map_err(|e| format!("tile data length mismatch: {e}"))?;

            let entity = app.world.spawn();
            app.world.add_component(entity, tilemap);
            // Tilemap origin at world (0, 0); the camera is centred on the map.
            app.world.add_component(entity, LocalTransform2D::default());
            app.world.add_component(
                entity,
                GlobalTransform2D {
                    position: Vec2::ZERO,
                    rotation: 0.0,
                    scale: Vec2::ONE,
                },
            );

            sort_order = sort_order.saturating_add(1);
            spawned_layers += 1;
        }
    }
    if spawned_layers == 0 {
        return Err("no tile layers produced any drawable tiles".to_string());
    }

    // Drive hydration / atlas upload / frame prep.
    app.run_once();

    // --- Build + execute the render graph ---------------------------------
    let mut graph = RenderGraph::new(target_w, target_h);
    graph.import_texture("hdr", color_target);
    TilemapRenderFeature::with_target("hdr").build(&mut graph, &app.world);
    graph.set_output("hdr");

    let gpu_ref = app
        .world
        .get_resource::<GpuDevice>()
        .ok_or("GpuDevice resource missing")?;
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    graph
        .execute_with_world(
            gpu_ref,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            &app.world,
        )
        .map_err(|e| format!("render graph execute failed: {e:?}"))?;

    // --- Read the framebuffer back ----------------------------------------
    let rgba = read_target_rgba(gpu_ref, &textures, color_target, target_w, target_h)?;

    // --- Write the PNG ----------------------------------------------------
    let img = image::RgbaImage::from_raw(target_w, target_h, rgba)
        .ok_or("framebuffer size did not match RGBA buffer length")?;
    img.save(output)
        .map_err(|e| format!("failed to write PNG '{}': {e}", output.display()))?;

    println!(
        "wrote {} ({}x{} px, {} tile layer slices)",
        output.display(),
        target_w,
        target_h,
        spawned_layers
    );
    Ok(())
}

/// Decode an embedded tileset's image and build a fully-loaded runtime
/// `Tileset` handle with its atlas `gpu_texture` populated. One `TileDef` is
/// emitted per tile cell (row-major over the tileset grid), matching the
/// importer's slicing so GID → local-id indexing lines up with the UV table.
fn build_runtime_tileset(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    source_dir: &Path,
    tileset: &EmbeddedTileset,
) -> Result<Handle<Tileset>, String> {
    let img_path: PathBuf = source_dir.join(&tileset.image.source);
    let dyn_img = image::open(&img_path).map_err(|e| {
        format!(
            "failed to decode tileset image '{}': {e}",
            img_path.display()
        )
    })?;
    let rgba = dyn_img.to_rgba8();
    let (atlas_w, atlas_h) = rgba.dimensions();

    let tex = upload_rgba_texture(gpu, textures, &rgba, atlas_w, atlas_h, "render_tmx_atlas")?;

    let atlas = TextureAtlas {
        key: tileset.name.clone(),
        texture: None,
        gpu_texture: Some(tex),
        sprites: Vec::new(),
        sprites_by_name: HashMap::new(),
        width: atlas_w,
        height: atlas_h,
        // Tilesets are pixel art; Nearest avoids cross-tile bilinear bleed.
        filter_mode: FilterMode::Nearest,
        // Source PNG is straight (non-premultiplied) alpha.
        alpha_mode: AlphaMode::Straight,
    };
    let atlas_handle = Handle::<TextureAtlas>::new(AssetId::new());
    atlas_handle.set_loading();
    atlas_handle.set_loaded(atlas);

    // One TileDef per cell. Tile id `i` lives at column `i % columns`, row
    // `i / columns` in the tileset image.
    let tw = tileset.tile_width;
    let th = tileset.tile_height;
    let cols = tileset.columns.max(1);
    let tiles: Vec<TileDef> = (0..tileset.tile_count)
        .map(|i| {
            let col = i % cols;
            let row = i / cols;
            let x = (col * tw) as f32;
            let y = (row * th) as f32;
            TileDef::from_rect(Rect2::new(
                Vec2::new(x, y),
                Vec2::new(x + tw as f32, y + th as f32),
            ))
        })
        .collect();

    let runtime = Tileset {
        atlas: atlas_handle,
        tile_size: UVec2::new(tw, th),
        tiles,
    };
    let handle = Handle::<Tileset>::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(runtime);
    Ok(handle)
}

/// Upload a tightly-packed RGBA8 image to a GPU texture, handling wgpu's
/// per-row copy alignment by padding rows in a staging copy when needed.
fn upload_rgba_texture(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    rgba: &[u8],
    width: u32,
    height: u32,
    label: &'static str,
) -> Result<TextureHandle, String> {
    let tex = textures.create(
        gpu,
        &TextureDescriptor {
            label,
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format: TARGET_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
        },
    );
    textures
        .write(
            gpu,
            tex,
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        )
        .map_err(|e| format!("atlas texture upload failed: {e:?}"))?;
    Ok(tex)
}

/// Partition a tile layer's raw GID grid down to the tileset-local ids that
/// belong to `[first_gid, first_gid + tile_count)`. Cells outside that range
/// (empty, or belonging to a different tileset) become `None`.
///
/// Rows are reversed (top row last) to convert Tiled's +Y-down layout to the
/// engine's +Y-up tilemap space — identical to `TiledMapImporter`. Returns
/// `None` when no cell in the layer lands in this tileset (so the caller can
/// skip emitting an all-empty Tilemap).
fn partition_layer_for_tileset(
    data: &[u32],
    width: u32,
    height: u32,
    first_gid: u32,
    tile_count: u32,
) -> Option<Vec<Option<u16>>> {
    if tile_count == 0 {
        return None;
    }
    let w = width as usize;
    let h = height as usize;
    let mut tiles: Vec<Option<u16>> = Vec::with_capacity(w * h);
    let mut hits = 0usize;

    for row in (0..h).rev() {
        let base = row * w;
        for &raw_gid in &data[base..base + w] {
            if raw_gid == 0 {
                tiles.push(None);
                continue;
            }
            // Mask Tiled flip bits (28-31); flip rendering is unsupported.
            let gid = raw_gid & 0x0FFF_FFFF;
            if gid < first_gid {
                tiles.push(None);
                continue;
            }
            let local = gid - first_gid;
            if local >= tile_count {
                tiles.push(None);
                continue;
            }
            let local_u16 = local as u16;
            if local_u16 == EMPTY_TILE {
                // Collides with the empty sentinel; treat as empty.
                tiles.push(None);
                continue;
            }
            tiles.push(Some(local_u16));
            hits += 1;
        }
    }

    (hits > 0).then_some(tiles)
}

/// Copy the color target back to host memory as tightly-packed RGBA8,
/// stripping wgpu's per-row copy padding.
fn read_target_rgba(
    gpu: &GpuDevice,
    textures: &TextureStore,
    target: TextureHandle,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, String> {
    let device = gpu.device();
    let texture = textures
        .texture(target)
        .map_err(|e| format!("target texture: {e:?}"))?;
    let unpadded_bpr = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bpr = unpadded_bpr.div_ceil(align) * align;

    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("render_tmx_readback"),
        size: (padded_bpr as u64) * (height as u64),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("render_tmx_readback_encoder"),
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
                bytes_per_row: Some(padded_bpr),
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
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = tx.send(result);
    });
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    rx.recv()
        .map_err(|e| format!("readback channel closed: {e}"))?
        .map_err(|e| format!("buffer map failed: {e:?}"))?;

    let mapped = slice.get_mapped_range();
    let mut out = Vec::with_capacity((unpadded_bpr as usize) * (height as usize));
    for row in 0..height as usize {
        let start = row * padded_bpr as usize;
        out.extend_from_slice(&mapped[start..start + unpadded_bpr as usize]);
    }
    Ok(out)
}

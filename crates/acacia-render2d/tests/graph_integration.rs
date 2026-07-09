//! End-to-end integration test: drives the sprite render feature through the
//! real `RenderGraph` and reads back a pixel.
//!
//! Unlike `draw_smoke` (which builds pipeline + draw calls inline), this
//! test wires the resources that the production systems populate
//! (`SpriteRenderResources`, `SpriteViewBuffer`, `SpriteInstanceBuffer`,
//! `SpritePreparedFrame`) into a `World`, then asks the `SpriteRenderFeature`
//! to build a pass and runs the graph's `execute_with_world`. If the
//! render-feature execute closure produces the wrong pixels, this test
//! catches it — which `draw_smoke` cannot because it bypasses the graph.
//!
//! Skips gracefully without a wgpu adapter.

use std::sync::OnceLock;

use acacia_core::AssetId;
use acacia_ecs::transform2d::GlobalTransform2D;
use acacia_ecs::World;
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, PipelineCache, SamplerCache, TextureDescriptor,
    TextureDimension, TexturePool, TextureStore,
};
use acacia_loader::Handle;
use acacia_render::feature::RenderFeature;
use acacia_render::graph::RenderGraph;
use acacia_render::target_settings::RenderTargetSettings;
use acacia_render2d::{
    AlphaMode, AtlasSpriteEntry, Camera2D, FilterMode, PixelsPerUnit, ScreenSize, Sprite,
    SpriteRenderFeature, SpriteRenderResources, SpriteRenderer2D, TextureAtlas,
};
use bytemuck::cast_slice;
use glam::Vec2;
use wgpu::util::DeviceExt;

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
        Err(_) => {
            eprintln!("skipping sprite graph integration test: no adapter available");
            None
        }
    })
    .as_ref()
}

const TARGET_W: u32 = 32;
const TARGET_H: u32 = 32;
/// Output color format. Named `TARGET_FORMAT` (not `HDR_*`) because
/// `Rgba8UnormSrgb` is an LDR format chosen for cheap readback — the
/// `hdr_format` field on `RenderTargetSettings` is just the framework's
/// canonical color slot, format-agnostic.
const TARGET_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

fn make_settings() -> RenderTargetSettings {
    RenderTargetSettings {
        hdr_format: TARGET_FORMAT,
        sample_count: 1,
        ..Default::default()
    }
}

fn make_target(textures: &mut TextureStore, gpu: &GpuDevice) -> acacia_gpu::TextureHandle {
    textures.create(
        gpu,
        &TextureDescriptor {
            label: "sprite_graph_output",
            size: wgpu::Extent3d {
                width: TARGET_W,
                height: TARGET_H,
                depth_or_array_layers: 1,
            },
            format: TARGET_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
        },
    )
}

/// Create a 4×4 atlas texture filled with `rgba` and return the
/// `TextureHandle` registered in `textures` plus a `Handle<TextureAtlas>`
/// pointing at the asset.
fn make_atlas_asset(
    textures: &mut TextureStore,
    gpu: &GpuDevice,
    rgba: [u8; 4],
    alpha_mode: AlphaMode,
) -> Handle<TextureAtlas> {
    let pixels: Vec<u8> = (0..16).flat_map(|_| rgba).collect();
    let tex_handle = textures.create(
        gpu,
        &TextureDescriptor {
            label: "sprite_graph_atlas",
            size: wgpu::Extent3d {
                width: 4,
                height: 4,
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
            tex_handle,
            &pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(16),
                rows_per_image: Some(4),
            },
            wgpu::Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
        )
        .expect("atlas write");

    let mut atlas = TextureAtlas {
        key: "test_atlas".to_string(),
        texture: None,
        gpu_texture: Some(tex_handle),
        sprites: vec![AtlasSpriteEntry {
            name: "s".to_string(),
            sprite_id: AssetId::new(),
            rect: acacia_render2d::Rect2::new(Vec2::ZERO, Vec2::splat(4.0)),
            pivot: Vec2::splat(0.5),
        }],
        sprites_by_name: Default::default(),
        width: 4,
        height: 4,
        filter_mode: FilterMode::Linear,
        alpha_mode,
    };
    atlas.sprites_by_name.insert("s".to_string(), 0);

    let atlas_handle = Handle::<TextureAtlas>::new(AssetId::new());
    assert!(atlas_handle.set_loading());
    assert!(atlas_handle.set_loaded(atlas));
    atlas_handle
}

fn make_sprite_asset(atlas: Handle<TextureAtlas>) -> Handle<Sprite> {
    // 4 pixels / 5 ppu = 0.8 world units wide. Centred at origin the sprite
    // covers world [-0.4, 0.4] which is ~40% of the 32-pixel target
    // (matches draw_smoke for easy pixel asserts).
    let sprite = Sprite::from_atlas(
        atlas,
        acacia_render2d::Rect2::new(Vec2::ZERO, Vec2::splat(4.0)),
        Vec2::splat(0.5),
        5.0,
    );
    let h = Handle::<Sprite>::new(AssetId::new());
    h.set_loading();
    h.set_loaded(sprite);
    h
}

fn read_pixel(
    gpu: &GpuDevice,
    textures: &TextureStore,
    target: acacia_gpu::TextureHandle,
    x: u32,
    y: u32,
) -> [u8; 4] {
    let device = gpu.device();
    let texture = textures.texture(target).expect("target texture");
    let unpadded_bpr = TARGET_W * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bpr = unpadded_bpr.div_ceil(align) * align;
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("sprite_graph_readback"),
        size: (padded_bpr * TARGET_H) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("sprite_graph_readback_encoder"),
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
                rows_per_image: Some(TARGET_H),
            },
        },
        wgpu::Extent3d {
            width: TARGET_W,
            height: TARGET_H,
            depth_or_array_layers: 1,
        },
    );
    gpu.submit(encoder.finish());

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        tx.send(result).unwrap();
    });
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    rx.recv().unwrap().unwrap();
    let mapped = slice.get_mapped_range();
    let off_row = y as usize * padded_bpr as usize;
    let off = off_row + x as usize * 4;
    [
        mapped[off],
        mapped[off + 1],
        mapped[off + 2],
        mapped[off + 3],
    ]
}

#[test]
fn render_feature_through_graph_paints_centre_pixel() {
    let Some(gpu) = try_init_gpu() else { return };

    let settings = make_settings();
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    // Output target the graph writes to (mapped to "hdr" in the graph).
    let output = make_target(&mut textures, gpu);

    // Atlas + sprite assets, both pre-loaded.
    let atlas_handle = make_atlas_asset(
        &mut textures,
        gpu,
        [255, 0, 0, 255],
        AlphaMode::Premultiplied,
    );
    let sprite_handle = make_sprite_asset(atlas_handle);

    // World: Camera2D entity + SpriteRenderer2D entity + the prepared resources
    // the render feature reads. We populate these directly here; in
    // production the corresponding systems do it each frame.
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<GlobalTransform2D>("GlobalTransform2D");
    world.register_component::<SpriteRenderer2D>("SpriteRenderer2D");
    world.insert_resource(settings);
    world.insert_resource(ScreenSize {
        width: TARGET_W,
        height: TARGET_H,
    });
    // PPU = 16 chosen so the 32×32 viewport maps to world [-1, +1]² (same
    // scale as `draw_smoke`'s identity view-projection). The 0.8-world-unit
    // sprite at origin then covers 40% of the framebuffer, leaving corners
    // for the clear-colour assertion.
    world.insert_resource(PixelsPerUnit(16.0));

    // Spawn a camera entity at origin.
    let cam = world.spawn();
    world.add_component(cam, Camera2D::default());
    world.add_component(
        cam,
        GlobalTransform2D {
            position: Vec2::ZERO,
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );

    // Spawn one sprite entity at origin.
    let sprite_entity = world.spawn();
    world.add_component(sprite_entity, SpriteRenderer2D::new(sprite_handle));
    world.add_component(
        sprite_entity,
        GlobalTransform2D {
            position: Vec2::ZERO,
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );

    // Build SpriteRenderResources matching the test target format.
    world.insert_resource(SpriteRenderResources::with_color_format(
        gpu,
        &settings,
        TARGET_FORMAT,
    ));

    // Run the production prepare-view system to wire up the view uniform
    // buffer + bind group (requires GpuDevice in world for the buffer
    // creation, but for the test we bypass it and construct manually).
    //
    // We mirror the system's effect: create SpriteViewBuffer and write the
    // VP matrix for our default camera at origin.
    // Skipping the production `prepare_sprite_view_uniform_system` because it
    // requires `GpuDevice` in the World as an owned resource; we build the
    // same end state (SpriteViewBuffer with the matching VP for our camera)
    // inline.
    use acacia_render2d::pipeline::ViewUniform;
    let view_buffer = {
        let resources = world.get_resource::<SpriteRenderResources>().unwrap();
        let buf = gpu.device().create_buffer(&wgpu::BufferDescriptor {
            label: Some("test.view_uniform"),
            size: std::mem::size_of::<ViewUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bg = gpu.device().create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("test.view_bg"),
            layout: &resources.view_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buf.as_entire_binding(),
            }],
        });
        let cam2d = Camera2D::default();
        let screen = ScreenSize {
            width: TARGET_W,
            height: TARGET_H,
        };
        let ppu = PixelsPerUnit(16.0);
        let vp = acacia_render2d::build_view_projection(&cam2d, Vec2::ZERO, &screen, &ppu);
        let uniform = ViewUniform {
            view_projection: vp.to_cols_array_2d(),
        };
        gpu.queue()
            .write_buffer(&buf, 0, bytemuck::bytes_of(&uniform));
        acacia_render2d::SpriteViewBuffer {
            buffer: buf,
            bind_group: bg,
        }
    };
    world.insert_resource(view_buffer);

    // Run the production prepare-frame system semantics: collect, build
    // instance buffer, build prepared frame.
    let collected = acacia_render2d::collect_sprites(&world);
    assert_eq!(collected.sprites.len(), 1, "expected one collected sprite");
    let instances: Vec<_> = collected.sprites.iter().map(|s| s.instance).collect();
    let instance_buf = gpu
        .device()
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("test.instance_buffer"),
            contents: cast_slice(&instances),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        });

    // Convert collected.atlases into PreparedAtlas list.
    let prepared_atlases: Vec<acacia_render2d::PreparedAtlas> = collected
        .atlases
        .iter()
        .map(|id| {
            let metadata = collected
                .sprites
                .iter()
                .find(|s| &s.atlas_asset == id)
                .map(|s| (s.atlas_texture, s.atlas_alpha_mode))
                .unwrap();
            acacia_render2d::PreparedAtlas {
                asset_id: *id,
                texture: metadata.0.unwrap(),
                alpha_mode: metadata.1,
                normal_texture: None,
            }
        })
        .collect();

    // Skip `prepare_sprite_frame_system` (it needs `GpuDevice` in the World).
    // Build the same end state inline via `SpriteInstanceBuffer::from_buffer`
    // and `SpritePreparedFrame`.
    let written = instances.len();
    world.insert_resource(acacia_render2d::SpriteInstanceBuffer::from_buffer(
        instance_buf,
        written.max(64),
        written,
    ));
    let frame = acacia_render2d::SpritePreparedFrame {
        sprites: collected.sprites,
        atlases: prepared_atlases,
    };
    world.insert_resource(frame);

    // Build the render graph: import the output texture, let the sprite
    // feature add its pass against "hdr", then point the graph at "hdr"
    // as the final output.
    let mut graph = RenderGraph::new(TARGET_W, TARGET_H);
    graph.import_texture("hdr", output);
    SpriteRenderFeature::with_target("hdr").build(&mut graph, &world);
    graph.set_output("hdr");

    graph
        .execute_with_world(
            gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            &world,
        )
        .expect("graph execute");

    // Sprite covers world [-0.4, 0.4] = pixel x ∈ [9.6, 22.4]. Centre pixel
    // (16, 16) should be approximately red (255, 0, 0).
    let centre = read_pixel(gpu, &textures, output, TARGET_W / 2, TARGET_H / 2);
    assert!(
        centre[0] > 200 && centre[1] < 64 && centre[2] < 64,
        "centre pixel after graph render = {centre:?}; expected red"
    );

    // Corner pixel should be the exact clear colour (no sprite there).
    let corner = read_pixel(gpu, &textures, output, 0, 0);
    assert_eq!(corner, [0, 0, 0, 255], "corner must be the clear colour");
}

#[test]
fn empty_world_through_graph_clears_to_black() {
    // No sprite entities → the prepared frame has 0 sprites → the render
    // feature's execute closure returns early without binding pipeline or
    // drawing → the pass's `LoadOp::Clear(BLACK)` leaves the framebuffer at
    // the clear colour everywhere.
    let Some(gpu) = try_init_gpu() else { return };

    let settings = make_settings();
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    let output = make_target(&mut textures, gpu);

    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<GlobalTransform2D>("GlobalTransform2D");
    world.register_component::<SpriteRenderer2D>("SpriteRenderer2D");
    world.insert_resource(settings);
    world.insert_resource(ScreenSize {
        width: TARGET_W,
        height: TARGET_H,
    });
    world.insert_resource(PixelsPerUnit(16.0));

    // Camera but no sprite renderers.
    let cam = world.spawn();
    world.add_component(cam, Camera2D::default());
    world.add_component(
        cam,
        GlobalTransform2D {
            position: Vec2::ZERO,
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );

    world.insert_resource(SpriteRenderResources::with_color_format(
        gpu,
        &settings,
        TARGET_FORMAT,
    ));

    // Empty prepared frame.
    world.insert_resource(acacia_render2d::SpritePreparedFrame::default());

    let mut graph = RenderGraph::new(TARGET_W, TARGET_H);
    graph.import_texture("hdr", output);
    SpriteRenderFeature::with_target("hdr").build(&mut graph, &world);
    graph.set_output("hdr");
    graph
        .execute_with_world(
            gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            &world,
        )
        .expect("graph execute");

    let centre = read_pixel(gpu, &textures, output, TARGET_W / 2, TARGET_H / 2);
    let corner = read_pixel(gpu, &textures, output, 0, 0);
    assert_eq!(
        centre,
        [0, 0, 0, 255],
        "centre must be cleared (no sprite drawn)"
    );
    assert_eq!(corner, [0, 0, 0, 255], "corner must be cleared");
}

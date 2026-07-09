//! FULL-PIPELINE GPU-driven unlit equivalence guard (slice 2).
//!
//! Where slice 1's `production_gpu_driven_equivalence` hand-builds the batch
//! inputs and the draw list, THIS test drives the **live production path**: a
//! real ECS `World` with real `MeshFilter` / `MeshRenderer` / `GlobalTransform3D`
//! components and a real `Camera3D`, the real `UnlitPlugin` schedule
//! (`collect_draw_lists` + `extract_instance_buffer` + the new
//! `build_gpu_driven_unlit_batches` producer), and the real `RenderPipeline`
//! features (`UnlitGpuCullFeature` + `OpaqueUnlitFeature`).
//!
//! The SAME world is rendered twice:
//!   * (a) `GpuDrivenUnlitConfig { enabled: false }` — the producer clears its
//!     resources, so the unlit forward pass runs the legacy per-entity
//!     `draw_indexed` loop.
//!   * (b) `GpuDrivenUnlitConfig { enabled: true }` — the producer groups the
//!     visible unlit opaque draws into `(mesh, material)` batches, the
//!     `UnlitGpuCullFeature` computes per-batch survivor counts on the GPU, and
//!     the `OpaqueUnlitFeature` GPU-driven branch draws every batch in ONE
//!     `multi_draw_indexed_indirect`, each instance sampling its own albedo from
//!     the bindless array.
//!
//! The scene: TWO meshes (small + large quad), TWO materials with DIFFERENT
//! albedo textures (RED vs BLUE), six instances mixing mesh x material at
//! non-overlapping in-frustum screen positions, plus one far outside the
//! frustum (so culling matters). Non-overlapping placement makes the two paths'
//! differing raster order irrelevant, so the framebuffers must match EXACTLY.
//!
//! The render graph is built directly from the live `RenderPipeline` features
//! (not the whole `render_pipeline_system`, which would route through
//! tonemap/composite/sRGB and defeat the byte-exact compare); the rest of the
//! pipeline — draw collection, instance extraction, batch building — runs as the
//! real scheduled systems via `App::update()`.
//!
//! Skips cleanly when no GPU adapter is present; asserts the bindless +
//! multi-draw features so an unsupported adapter fails loudly.

use acacia_app::App;
use acacia_core::AssetId;
use acacia_ecs::GlobalTransform3D;
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, PipelineCache, SamplerCache, Tex2DRegistry,
    TextureDescriptor, TextureHandle, TexturePool, TextureStore,
};
use acacia_image::{Image, ImageFormat};
use acacia_loader::Handle;
use acacia_material::{
    GpuDrivenUnlitConfig, OpaqueUnlitFeature, UnlitGpuCullFeature, UnlitMaterial,
};
use acacia_mesh::{BoundingBox, Mesh, VertexFormat};
use acacia_render::camera::{Camera3D, Projection};
use acacia_render::components::{MaterialId, MeshFilter, MeshRenderer};
use acacia_render::graph::RenderGraph;
use acacia_render::{RenderFeature, RenderTargetSettings};
use glam::{Mat4, Quat, Vec3};

const VIEW_WIDTH: u32 = 128;
const VIEW_HEIGHT: u32 = 128;

/// Distinct albedos for the two materials, as 1x1 RGBA8 images.
const RED: [u8; 4] = [220, 30, 40, 255];
const BLUE: [u8; 4] = [30, 60, 220, 255];
/// Dark-green clear colour, distinct from both albedos and never produced by a
/// quad, so quad-vs-background is unambiguous.
const CLEAR_COLOR: wgpu::Color = wgpu::Color {
    r: 0.0,
    g: 0.15,
    b: 0.0,
    a: 1.0,
};

/// Create a fresh GPU device, or `None` when no adapter is available (so the
/// test skips cleanly). Unlike the slice-1 proof, this test needs the device
/// *inside* an ECS `World` (the real scheduled systems pull `Res<GpuDevice>`),
/// and `GpuDevice` is not `Clone`, so each render owns its own device. Two
/// short-lived devices per test run is fine on the headless adapter.
fn make_gpu() -> Option<GpuDevice> {
    match GpuDevice::new(None) {
        Ok(device) => Some(device),
        Err(_) => {
            eprintln!("skipping production_gpu_driven_equivalence_live test: no adapter available");
            None
        }
    }
}

/// A camera-facing quad (XY plane, +Z normal, CCW front face) of the given
/// half-size, centred at the origin, as a loaded `Mesh` asset handle.
fn facing_quad_handle(half: f32) -> Handle<Mesh> {
    let positions = vec![
        [-half, -half, 0.0],
        [half, -half, 0.0],
        [half, half, 0.0],
        [-half, half, 0.0],
    ];
    let normals = vec![[0.0, 0.0, 1.0]; 4];
    let uvs = vec![[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
    let indices = vec![0u32, 1, 2, 2, 3, 0];
    let mesh = Mesh {
        positions,
        normals,
        uvs: uvs.clone(),
        uv_sets: vec![uvs],
        colors: Vec::new(),
        tangents: Vec::new(),
        indices,
        bounds: BoundingBox {
            min: [-half, -half, 0.0],
            max: [half, half, 0.0],
        },
        vertex_format: VertexFormat::PositionNormalUv,
        lods: Vec::new(),
    };
    let handle = Handle::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(mesh);
    handle
}

/// A loaded 1x1 RGBA8 `Image` asset handle filled with `rgba`.
fn solid_image_handle(rgba: [u8; 4]) -> Handle<Image> {
    let image = Image {
        width: 1,
        height: 1,
        format: ImageFormat::Rgba8,
        data: rgba.to_vec(),
        mips: Vec::new(),
    };
    let handle = Handle::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(image);
    handle
}

/// A loaded 2x2 RGBA8 `Image` (four distinct texels) so non-identity tiling
/// visibly changes which texel a quad samples. Single mip level (no generated
/// mips), uploaded as sRGB by the production path -- the SAME texture both the
/// legacy group-3 sampler and the bindless sampler read, so sampling is
/// byte-identical between the two paths.
fn quad_image_handle(texels: [[u8; 4]; 4]) -> Handle<Image> {
    let mut data = Vec::with_capacity(16);
    for t in texels {
        data.extend_from_slice(&t);
    }
    let image = Image {
        width: 2,
        height: 2,
        format: ImageFormat::Rgba8,
        data,
        mips: Vec::new(),
    };
    let handle = Handle::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(image);
    handle
}

/// An UNLOADED 1x1 RGBA8 `Image` asset handle: set to loading but never loaded,
/// so the production material path resolves no GPU texture for it and the draw
/// is INELIGIBLE for the GPU-driven path (it renders via the legacy leftover
/// loop with the white fallback + `has_texture = 0`, i.e. its base_color). Used
/// to keep a genuine ineligible leftover in the coexistence proofs now that
/// base_color / tiling / offset / cutoff no longer gate eligibility.
fn unloaded_image_handle() -> Handle<Image> {
    let handle = Handle::new(AssetId::new());
    handle.set_loading();
    handle
}

/// Read back an Rgba8Unorm texture into a flat RGBA byte vec (row-major,
/// unpadded), undoing wgpu's row alignment.
fn read_rgba8(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
    width: u32,
    height: u32,
) -> Vec<u8> {
    let unpadded_bytes_per_row = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;
    let total_bytes = (padded_bytes_per_row * height) as u64;
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("equivalence_live_readback"),
        size: total_bytes,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let texture = textures.texture(handle).unwrap();
    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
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
                bytes_per_row: Some(padded_bytes_per_row),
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
        tx.send(result).unwrap();
    });
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    rx.recv().unwrap().unwrap();

    let mapped = slice.get_mapped_range();
    let mut out = vec![0u8; (width * height * 4) as usize];
    for y in 0..height as usize {
        let src = y * padded_bytes_per_row as usize;
        let dst = y * (width * 4) as usize;
        out[dst..dst + (width * 4) as usize]
            .copy_from_slice(&mapped[src..src + (width * 4) as usize]);
    }
    out
}

/// One scene entity: which mesh (index), which material (index), world position.
#[derive(Clone, Copy)]
struct SceneItem {
    mesh: usize,
    material: usize,
    position: Vec3,
}

/// How a material sources its albedo texture.
#[derive(Clone)]
enum Albedo {
    /// A loaded 1x1 solid colour.
    Solid([u8; 4]),
    /// A loaded 2x2 four-texel image (so tiling visibly matters).
    Quad([[u8; 4]; 4]),
    /// No albedo texture at all (`has_texture = 0`): the fragment output is
    /// `base_color * vertex_color`.
    None,
    /// An albedo handle that never finishes loading, so no GPU texture
    /// resolves: the material is GPU-driven-INELIGIBLE and renders via the
    /// legacy leftover loop (white fallback, `has_texture = 0`).
    Unloaded,
}

/// One material the scene defines: its albedo source plus the unlit fragment
/// fields (`base_color` / `tiling` / `offset` / `alpha_mode`). With per-material
/// `MaterialParams` (slice 4) every *opaque or cutoff* unlit material -- any
/// base colour, any tiling/offset, textured or not -- is GPU-driven-eligible
/// and reproduced byte-identically. Only a material whose albedo never loads
/// ([`Albedo::Unloaded`]) stays INELIGIBLE (legacy leftover), exercising
/// coexistence.
#[derive(Clone)]
struct MaterialSpec {
    albedo: Albedo,
    base_color: [f32; 4],
    tiling: [f32; 2],
    offset: [f32; 2],
    alpha_mode: acacia_material::AlphaMode,
}

impl MaterialSpec {
    /// A neutral material with the given solid albedo: white base colour,
    /// identity tiling/offset, opaque.
    fn neutral(albedo: [u8; 4]) -> Self {
        Self {
            albedo: Albedo::Solid(albedo),
            base_color: [1.0, 1.0, 1.0, 1.0],
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            alpha_mode: acacia_material::AlphaMode::Opaque,
        }
    }
}

fn channels_close(a: [u8; 4], b: [u8; 4], tol: u8) -> bool {
    a[0].abs_diff(b[0]) <= tol
        && a[1].abs_diff(b[1]) <= tol
        && a[2].abs_diff(b[2]) <= tol
        && a[3].abs_diff(b[3]) <= tol
}

/// The fixed camera the scene uses (z=5 looking down -Z, 60deg fov, square).
fn scene_view_proj() -> Mat4 {
    let fov_y = std::f32::consts::FRAC_PI_3;
    let aspect = VIEW_WIDTH as f32 / VIEW_HEIGHT as f32;
    let view = Mat4::look_at_rh(Vec3::new(0.0, 0.0, 5.0), Vec3::ZERO, Vec3::Y);
    let proj = Mat4::perspective_rh(fov_y, aspect, 0.1, 100.0);
    proj * view
}

/// Build the live `App`, populate it with the scene, drive the real PreRender
/// systems (`collect_draw_lists`, `extract_instance_buffer`,
/// `build_gpu_driven_unlit_batches`) via `App::update()` with NO `FrameTarget`
/// (so `render_pipeline_system` no-ops), then build the unlit graph directly
/// from the live `RenderPipeline` features and read the colour attachment back.
fn render_scene(
    items: &[SceneItem],
    materials: &[MaterialSpec],
    gpu_driven: bool,
) -> Option<Vec<u8>> {
    let width = VIEW_WIDTH;
    let height = VIEW_HEIGHT;
    let gpu = make_gpu()?;

    let target_settings = RenderTargetSettings {
        sample_count: 1,
        hdr_format: wgpu::TextureFormat::Rgba8Unorm,
        ..RenderTargetSettings::default()
    };

    let mut app = App::new();
    // GPU stores must exist before UnlitPlugin so it compiles the real pipeline
    // resources (UnlitPipelineRes/InstanceGpuBuffer/CameraUniformBuffer/...).
    app.add_resource(gpu);
    app.add_resource(BufferStore::new());
    app.add_resource(TextureStore::new());
    app.add_resource(BindGroupStore::new());
    app.add_resource(SamplerCache::new());
    app.add_resource(Tex2DRegistry::new());
    // Force the linear 8-bit attachment so the readback is byte-exact.
    app.add_resource(target_settings);
    // The per-frame routing switch under test.
    app.add_resource(GpuDrivenUnlitConfig {
        enabled: gpu_driven,
    });

    app.add_plugin(acacia_render::RenderGraphPlugin);
    app.add_plugin(acacia_material::UnlitPlugin);
    // RenderGraphPlugin registers Camera3D / MeshFilter / MeshRenderer; the core
    // transform is not auto-registered, so do it before spawning.
    app.world
        .register_component::<GlobalTransform3D>("GlobalTransform3D");

    // Two meshes (small + large quad). Materials come from the caller's specs:
    // each carries its own albedo plus the group-3 uniform fields that decide
    // GPU-driven eligibility (neutral => eligible; tinted => legacy leftover).
    let mesh_handles = [facing_quad_handle(0.30), facing_quad_handle(0.55)];
    let material_ids: Vec<MaterialId> = materials
        .iter()
        .map(|_| MaterialId(AssetId::new()))
        .collect();
    {
        let store = app.world.resource_mut::<acacia_material::MaterialStore>();
        for (mid, spec) in material_ids.iter().zip(materials.iter()) {
            let albedo_texture = match &spec.albedo {
                Albedo::Solid(rgba) => Some(solid_image_handle(*rgba)),
                Albedo::Quad(texels) => Some(quad_image_handle(*texels)),
                Albedo::None => None,
                Albedo::Unloaded => Some(unloaded_image_handle()),
            };
            store.insert(
                *mid,
                UnlitMaterial {
                    base_color: spec.base_color,
                    albedo_texture,
                    albedo_runtime_texture: None,
                    alpha_mode: spec.alpha_mode,
                    tiling: spec.tiling,
                    offset: spec.offset,
                    double_sided: false,
                    ..Default::default()
                },
            );
        }
    }

    // Camera3D at z=5 looking down -Z.
    let cam_pos = Vec3::new(0.0, 0.0, 5.0);
    let fov_y = std::f32::consts::FRAC_PI_3;
    let aspect = width as f32 / height as f32;
    let camera_entity = app.world.spawn();
    app.world.add_component(
        camera_entity,
        Camera3D {
            projection: Projection::Perspective {
                fov_y,
                aspect,
                near: 0.1,
                far: 100.0,
            },
            priority: 0,
            enabled: true,
            ..Default::default()
        },
    );
    app.world.add_component(
        camera_entity,
        GlobalTransform3D {
            position: cam_pos,
            // Node forward is local +Z; rotating 180 deg about Y reconstructs the
            // exact view matrix the old -Z-forward identity camera produced (look
            // from +z toward the origin), so screen-space pixel positions of the
            // instances are unchanged.
            rotation: Quat::from_rotation_y(std::f32::consts::PI),
            scale: Vec3::ONE,
        },
    );

    // Scene entities.
    for item in items {
        let entity = app.world.spawn();
        app.world.assign_id(entity);
        app.world.add_component(
            entity,
            MeshFilter {
                mesh: mesh_handles[item.mesh].clone(),
                lod_meshes: Vec::new(),
            },
        );
        app.world.add_component(
            entity,
            MeshRenderer {
                material: material_ids[item.material],
                enabled: true,
                sort_layer: 0,
                sort_order: 0,
                casts_shadows: false,
            },
        );
        app.world.add_component(
            entity,
            GlobalTransform3D {
                position: item.position,
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
    }

    // Drive the real PreRender producers. No FrameTarget => the Render-phase
    // `render_pipeline_system` early-returns, leaving the GPU resources in the
    // world for us to render with directly below.
    app.update();

    // Build the unlit graph from the live pipeline features (cull + unlit only),
    // exactly as `RenderPipeline::build_graph` would but scoped to the unlit
    // forward pass so the readback is the raw HDR attachment (no tonemap/sRGB).
    let world = &mut app.world;
    let gpu_dev = world.remove_resource::<GpuDevice>().unwrap();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let mut textures = world.remove_resource::<TextureStore>().unwrap();
    let mut buffers = world.remove_resource::<BufferStore>().unwrap();
    let pipelines = PipelineCache::new();
    let bind_groups = world.remove_resource::<BindGroupStore>().unwrap();
    let samplers = world.remove_resource::<SamplerCache>().unwrap();

    // Output attachment the unlit forward pass renders into (and we read back).
    let color_target = textures.create(
        &gpu_dev,
        &TextureDescriptor {
            label: "equivalence_live_color",
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );

    let mut graph = RenderGraph::new(width, height);
    graph.import_texture("hdr", color_target);
    graph.set_clear_color(CLEAR_COLOR);
    UnlitGpuCullFeature.build(&mut graph, world);
    OpaqueUnlitFeature.build(&mut graph, world);
    graph.set_output("hdr");

    graph
        .execute_with_world(
            &gpu_dev,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            world,
        )
        .expect("live unlit forward graph should execute");

    let pixels = read_rgba8(&gpu_dev, &textures, color_target, width, height);

    world.insert_resource(gpu_dev);
    world.insert_resource(textures);
    world.insert_resource(buffers);
    world.insert_resource(bind_groups);
    world.insert_resource(samplers);

    Some(pixels)
}

/// Assert the adapter advertises the bindless + multi-draw features the
/// GPU-driven multi-material path needs, on a throwaway device, so an
/// unsupported adapter fails loudly rather than silently passing a proof that
/// never exercised the GPU-driven branch. Returns `false` when no adapter is
/// present (so the caller skips cleanly).
fn assert_bindless_features_or_skip() -> bool {
    let Some(probe) = make_gpu() else {
        return false;
    };
    let bindless_features = wgpu::Features::TEXTURE_BINDING_ARRAY
        | wgpu::Features::SAMPLED_TEXTURE_AND_STORAGE_BUFFER_ARRAY_NON_UNIFORM_INDEXING
        | wgpu::Features::PARTIALLY_BOUND_BINDING_ARRAY;
    assert!(
        probe.features().contains(bindless_features),
        "expected bindless features for the GPU-driven multi-material path"
    );
    assert!(
        probe.supports_multi_draw_indirect(),
        "expected multi-draw indirect support for the multi-batch GPU-driven draw"
    );
    true
}

#[test]
fn live_legacy_and_gpu_driven_unlit_are_pixel_identical() {
    // The GPU-driven multi-material path needs the bindless features + multi
    // draw; assert them up front so an unsupported adapter fails loudly.
    if !assert_bindless_features_or_skip() {
        return;
    }

    let start = std::time::Instant::now();

    // Six in-frustum instances on a non-overlapping 3x2 grid (mixing mesh and
    // material), plus one far outside the frustum so culling matters.
    let in_frustum: [SceneItem; 6] = [
        SceneItem {
            mesh: 0,
            material: 0,
            position: Vec3::new(-1.6, 1.2, 0.0),
        }, // small RED
        SceneItem {
            mesh: 1,
            material: 1,
            position: Vec3::new(0.0, 1.2, 0.0),
        }, // large BLUE
        SceneItem {
            mesh: 0,
            material: 1,
            position: Vec3::new(1.6, 1.2, 0.0),
        }, // small BLUE
        SceneItem {
            mesh: 1,
            material: 0,
            position: Vec3::new(-1.6, -1.2, 0.0),
        }, // large RED
        SceneItem {
            mesh: 0,
            material: 0,
            position: Vec3::new(0.0, -1.2, 0.0),
        }, // small RED
        SceneItem {
            mesh: 1,
            material: 1,
            position: Vec3::new(1.6, -1.2, 0.0),
        }, // large BLUE
    ];
    let culled = SceneItem {
        mesh: 0,
        material: 0,
        position: Vec3::new(100.0, 0.0, 0.0),
    };
    let mut items: Vec<SceneItem> = in_frustum.to_vec();
    items.push(culled);

    let view_proj = scene_view_proj();

    // Two neutral (GPU-driven-eligible) materials: RED and BLUE albedo.
    let materials = [MaterialSpec::neutral(RED), MaterialSpec::neutral(BLUE)];

    let Some(legacy) = render_scene(&items, &materials, false) else {
        return;
    };
    let Some(gpu_driven) = render_scene(&items, &materials, true) else {
        return;
    };

    let width = VIEW_WIDTH;
    let height = VIEW_HEIGHT;
    let at = |pixels: &[u8], x: u32, y: u32| -> [u8; 4] {
        let i = ((y * width + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    let project = |world_pos: Vec3| -> (u32, u32) {
        let clip = view_proj * world_pos.extend(1.0);
        let ndc = clip.truncate() / clip.w;
        let sx = ((ndc.x * 0.5 + 0.5) * width as f32).round() as i32;
        let sy = ((0.5 - ndc.y * 0.5) * height as f32).round() as i32;
        (
            sx.clamp(0, width as i32 - 1) as u32,
            sy.clamp(0, height as i32 - 1) as u32,
        )
    };

    let clear_rgba = [
        (CLEAR_COLOR.r * 255.0).round() as u8,
        (CLEAR_COLOR.g * 255.0).round() as u8,
        (CLEAR_COLOR.b * 255.0).round() as u8,
        255,
    ];

    // --- Non-trivial bounded coverage in the GPU-driven image.
    let covered = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .filter(|&(x, y)| !channels_close(at(&gpu_driven, x, y), clear_rgba, 6))
        .count();
    assert!(
        covered > 0 && (covered as u32) < width * height,
        "GPU-driven image should have bounded non-clear coverage, got {covered}/{}",
        width * height
    );

    // --- Each in-frustum instance covers its projected centre with a non-clear
    // colour that MATCHES the legacy render there (the albedo is uploaded as
    // sRGB by the production texture path, so we compare against the legacy
    // bytes rather than the raw RED/BLUE constants). The RED vs BLUE materials
    // must also produce visibly distinct colours, proving each instance sampled
    // its OWN material's albedo through the bindless array.
    let mut red_seen: Option<[u8; 4]> = None;
    let mut blue_seen: Option<[u8; 4]> = None;
    for item in &in_frustum {
        let (sx, sy) = project(item.position);
        let px = at(&gpu_driven, sx, sy);
        assert!(
            !channels_close(px, clear_rgba, 6),
            "GPU-driven instance (mesh {}, material {}) at screen ({sx},{sy}) \
             should be covered, got clear {px:?}",
            item.mesh,
            item.material
        );
        assert_eq!(
            px,
            at(&legacy, sx, sy),
            "GPU-driven instance (mesh {}, material {}) at ({sx},{sy}) must match \
             the legacy pixel there",
            item.mesh,
            item.material
        );
        if item.material == 0 {
            red_seen = Some(px);
        } else {
            blue_seen = Some(px);
        }
    }
    let (red_px, blue_px) = (red_seen.unwrap(), blue_seen.unwrap());
    assert!(
        !channels_close(red_px, blue_px, 20),
        "RED-material ({red_px:?}) and BLUE-material ({blue_px:?}) instances should \
         sample visibly distinct albedos via the bindless array"
    );

    // --- The culled instance's projected centre is clear in BOTH images.
    let (cx, cy) = project(culled.position);
    assert!(
        channels_close(at(&legacy, cx, cy), clear_rgba, 6),
        "legacy: culled instance at ({cx},{cy}) should be clear, got {:?}",
        at(&legacy, cx, cy)
    );
    assert!(
        channels_close(at(&gpu_driven, cx, cy), clear_rgba, 6),
        "gpu-driven: culled instance at ({cx},{cy}) should be clear, got {:?}",
        at(&gpu_driven, cx, cy)
    );

    // --- THE equivalence assertion: byte-for-byte identical framebuffers.
    assert_eq!(
        legacy.len(),
        gpu_driven.len(),
        "framebuffer sizes must match"
    );
    let mut first_diff: Option<(u32, u32, [u8; 4], [u8; 4])> = None;
    let mut diff_count = 0u64;
    for y in 0..height {
        for x in 0..width {
            let a = at(&legacy, x, y);
            let b = at(&gpu_driven, x, y);
            if a != b {
                diff_count += 1;
                if first_diff.is_none() {
                    first_diff = Some((x, y, a, b));
                }
            }
        }
    }
    assert!(
        first_diff.is_none(),
        "live legacy vs GPU-driven differ at {diff_count} pixel(s); first at {:?} \
         (legacy={:?}, gpu_driven={:?})",
        first_diff.map(|d| (d.0, d.1)),
        first_diff.map(|d| d.2),
        first_diff.map(|d| d.3),
    );

    eprintln!(
        "production_gpu_driven_equivalence_live: live legacy == live gpu_driven, \
         {} in-frustum instances (2 meshes x 2 materials), 1 culled, \
         {covered} covered px, ran in {:.2?}",
        in_frustum.len(),
        start.elapsed()
    );
}

/// COEXISTENCE (slice 3): a MIXED scene where some visible unlit opaque draws
/// are GPU-driven-ELIGIBLE (neutral `UnlitMaterial`, distinct albedos) and one
/// is INELIGIBLE (a non-neutral `UnlitMaterial` -- tinted `base_color` -- so it
/// fails the eligibility gate but still renders unlit). Plus one culled.
///
/// Rendered with the flag OFF (every draw legacy) and ON (eligible draws go
/// GPU-driven via the bindless `multi_draw_indexed_indirect` while the
/// ineligible leftover renders via the legacy per-entity loop IN THE SAME unlit
/// forward pass). The two framebuffers must be BYTE-FOR-BYTE identical.
///
/// This proves the producer partitions (eligible batched + ineligible left in
/// `draw_lists.unlit`) and the draw branch coexists (GPU-driven batch then
/// legacy leftovers), with the GPU-driven group-3 representative taken from an
/// eligible (neutral) command -- not the ineligible leftover, whose non-neutral
/// uniform would otherwise corrupt the whole bindless batch.
#[test]
fn live_mixed_eligible_and_ineligible_unlit_coexist_pixel_identical() {
    if !assert_bindless_features_or_skip() {
        return;
    }

    let start = std::time::Instant::now();

    // Materials: 0 = neutral RED (eligible), 1 = neutral BLUE (eligible),
    // 2 = INELIGIBLE -- its albedo never loads, so no GPU texture resolves and
    // the producer leaves it on the legacy path. Its tinted base_color makes the
    // fragment output (white-fallback, has_texture = 0 => base_color) a distinct,
    // non-clear colour. (With slice-4 per-material params a non-white base_color
    // is no longer enough to force the legacy path, so the unloaded albedo is
    // what keeps this a genuine ineligible leftover.)
    const YELLOW_TINT: [f32; 4] = [1.0, 0.78, 0.0, 1.0];
    let materials = [
        MaterialSpec::neutral(RED),
        MaterialSpec::neutral(BLUE),
        MaterialSpec {
            albedo: Albedo::Unloaded,
            base_color: YELLOW_TINT,
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            alpha_mode: acacia_material::AlphaMode::Opaque,
        },
    ];

    // Four eligible in-frustum draws (mixing both meshes + both neutral
    // materials) and ONE ineligible draw, all at non-overlapping screen
    // positions, plus one culled eligible draw far outside the frustum.
    let eligible: [SceneItem; 4] = [
        SceneItem {
            mesh: 0,
            material: 0,
            position: Vec3::new(-1.6, 1.2, 0.0),
        }, // small RED
        SceneItem {
            mesh: 1,
            material: 1,
            position: Vec3::new(0.0, 1.2, 0.0),
        }, // large BLUE
        SceneItem {
            mesh: 0,
            material: 1,
            position: Vec3::new(1.6, 1.2, 0.0),
        }, // small BLUE
        SceneItem {
            mesh: 1,
            material: 0,
            position: Vec3::new(-1.6, -1.2, 0.0),
        }, // large RED
    ];
    // The single ineligible (tinted) unlit opaque draw.
    let ineligible = SceneItem {
        mesh: 1,
        material: 2,
        position: Vec3::new(0.0, -1.2, 0.0),
    };
    let culled = SceneItem {
        mesh: 0,
        material: 0,
        position: Vec3::new(100.0, 0.0, 0.0),
    };
    let mut items: Vec<SceneItem> = eligible.to_vec();
    items.push(ineligible);
    items.push(culled);

    let view_proj = scene_view_proj();

    let Some(legacy) = render_scene(&items, &materials, false) else {
        return;
    };
    let Some(gpu_driven) = render_scene(&items, &materials, true) else {
        return;
    };

    let width = VIEW_WIDTH;
    let height = VIEW_HEIGHT;
    let at = |pixels: &[u8], x: u32, y: u32| -> [u8; 4] {
        let i = ((y * width + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    let project = |world_pos: Vec3| -> (u32, u32) {
        let clip = view_proj * world_pos.extend(1.0);
        let ndc = clip.truncate() / clip.w;
        let sx = ((ndc.x * 0.5 + 0.5) * width as f32).round() as i32;
        let sy = ((0.5 - ndc.y * 0.5) * height as f32).round() as i32;
        (
            sx.clamp(0, width as i32 - 1) as u32,
            sy.clamp(0, height as i32 - 1) as u32,
        )
    };

    let clear_rgba = [
        (CLEAR_COLOR.r * 255.0).round() as u8,
        (CLEAR_COLOR.g * 255.0).round() as u8,
        (CLEAR_COLOR.b * 255.0).round() as u8,
        255,
    ];

    // --- Every ELIGIBLE in-frustum instance is covered in the GPU-driven image
    // and MATCHES the legacy pixel there. In the flag-on render these went
    // through the bindless GPU-driven batch; matching legacy (where they went
    // per-entity) proves the GPU-driven path reproduced them. RED vs BLUE must
    // be visibly distinct (each sampled its own albedo via the bindless array).
    let mut red_seen: Option<[u8; 4]> = None;
    let mut blue_seen: Option<[u8; 4]> = None;
    for item in &eligible {
        let (sx, sy) = project(item.position);
        let px = at(&gpu_driven, sx, sy);
        assert!(
            !channels_close(px, clear_rgba, 6),
            "eligible instance (mesh {}, material {}) at ({sx},{sy}) should be covered, got {px:?}",
            item.mesh,
            item.material
        );
        assert_eq!(
            px,
            at(&legacy, sx, sy),
            "eligible (GPU-driven) instance (mesh {}, material {}) at ({sx},{sy}) must match legacy",
            item.mesh,
            item.material
        );
        if item.material == 0 {
            red_seen = Some(px);
        } else {
            blue_seen = Some(px);
        }
    }
    let (red_px, blue_px) = (red_seen.unwrap(), blue_seen.unwrap());
    assert!(
        !channels_close(red_px, blue_px, 20),
        "RED ({red_px:?}) and BLUE ({blue_px:?}) eligible instances should sample distinct albedos"
    );

    // --- The INELIGIBLE instance is present (non-clear) in BOTH images and the
    // GPU-driven image matches legacy there. It rendered via the legacy leftover
    // loop in the flag-on render, so this confirms the legacy path coexisted
    // with the GPU-driven batch in the same pass. Its colour must also differ
    // from the eligible RED/BLUE (a genuinely separate draw, not a batch echo).
    let (ix, iy) = project(ineligible.position);
    let ineligible_legacy = at(&legacy, ix, iy);
    let ineligible_gpu = at(&gpu_driven, ix, iy);
    assert!(
        !channels_close(ineligible_legacy, clear_rgba, 6),
        "legacy: ineligible (tinted) instance at ({ix},{iy}) should be covered, got {ineligible_legacy:?}"
    );
    assert!(
        !channels_close(ineligible_gpu, clear_rgba, 6),
        "gpu-driven: ineligible (tinted) leftover at ({ix},{iy}) should be covered (legacy path), got {ineligible_gpu:?}"
    );
    assert_eq!(
        ineligible_gpu, ineligible_legacy,
        "ineligible leftover at ({ix},{iy}) must render identically (legacy path) in both renders"
    );
    assert!(
        !channels_close(ineligible_gpu, red_px, 20) && !channels_close(ineligible_gpu, blue_px, 20),
        "ineligible (tinted, {ineligible_gpu:?}) should be visibly distinct from the eligible \
         RED ({red_px:?}) / BLUE ({blue_px:?}) instances"
    );

    // --- The culled instance's projected centre is clear in BOTH images.
    let (cx, cy) = project(culled.position);
    assert!(
        channels_close(at(&legacy, cx, cy), clear_rgba, 6),
        "legacy: culled instance at ({cx},{cy}) should be clear, got {:?}",
        at(&legacy, cx, cy)
    );
    assert!(
        channels_close(at(&gpu_driven, cx, cy), clear_rgba, 6),
        "gpu-driven: culled instance at ({cx},{cy}) should be clear, got {:?}",
        at(&gpu_driven, cx, cy)
    );

    // --- Bounded non-clear coverage in the GPU-driven image (it drew something,
    // but not the whole frame).
    let covered = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .filter(|&(x, y)| !channels_close(at(&gpu_driven, x, y), clear_rgba, 6))
        .count();
    assert!(
        covered > 0 && (covered as u32) < width * height,
        "GPU-driven mixed image should have bounded non-clear coverage, got {covered}/{}",
        width * height
    );

    // --- THE equivalence assertion: byte-for-byte identical framebuffers across
    // the all-legacy render and the coexisting (GPU-driven eligible + legacy
    // leftover) render.
    assert_eq!(
        legacy.len(),
        gpu_driven.len(),
        "framebuffer sizes must match"
    );
    let mut first_diff: Option<(u32, u32, [u8; 4], [u8; 4])> = None;
    let mut diff_count = 0u64;
    for y in 0..height {
        for x in 0..width {
            let a = at(&legacy, x, y);
            let b = at(&gpu_driven, x, y);
            if a != b {
                diff_count += 1;
                if first_diff.is_none() {
                    first_diff = Some((x, y, a, b));
                }
            }
        }
    }
    assert!(
        first_diff.is_none(),
        "live mixed legacy vs coexisting GPU-driven differ at {diff_count} pixel(s); first at {:?} \
         (legacy={:?}, gpu_driven={:?})",
        first_diff.map(|d| (d.0, d.1)),
        first_diff.map(|d| d.2),
        first_diff.map(|d| d.3),
    );

    eprintln!(
        "production_gpu_driven_equivalence_live (mixed): legacy == coexisting gpu_driven, \
         {} eligible (GPU-driven) + 1 ineligible (legacy leftover) in-frustum, 1 culled, \
         {covered} covered px, ran in {:.2?}",
        eligible.len(),
        start.elapsed()
    );
}

/// VARIED PER-MATERIAL PARAMS (slice 4): a scene whose eligible materials
/// exercise EVERY per-material field the bindless `MaterialParams` storage
/// buffer now carries, all batched into ONE GPU-driven draw:
///   * a non-white `base_color` over a solid albedo (tint),
///   * a non-identity `tiling` + `offset` over a 2x2 four-texel albedo (so the
///     tiling/offset genuinely select texels),
///   * a NO-texture coloured material (`has_texture = 0` => `base_color`),
///   * an alpha-CUTOFF material (opaque-equivalent raster; alpha 1.0 > cutoff,
///     so it is not discarded but proves cutoff is reproduced),
/// PLUS one INELIGIBLE leftover (an albedo that never loads, so it renders via
/// the legacy per-entity loop), PLUS one culled.
///
/// Rendered flag-OFF (every draw legacy, each per-material uniform applied by
/// the group-3 path) and flag-ON (the four eligible draws batched through the
/// bindless `multi_draw_indexed_indirect`, each instance deriving its colour
/// from its own `MaterialParams` slot; the ineligible leftover legacy). The two
/// framebuffers must be BYTE-FOR-BYTE identical -- proving the per-material
/// params reproduce the legacy per-material group-3 uniforms EXACTLY across
/// base_color, tiling, offset, has_texture, and alpha_cutoff at once.
#[test]
fn live_varied_per_material_params_gpu_driven_pixel_identical() {
    if !assert_bindless_features_or_skip() {
        return;
    }

    let start = std::time::Instant::now();

    // A 2x2 albedo with four clearly distinct texels so tiling/offset select
    // different texels (top-left magenta, top-right cyan, bottom-left orange,
    // bottom-right white). The exact bytes are irrelevant to the equivalence
    // proof (both paths sample the SAME texture with matched samplers); they
    // only make the textured-with-tiling draw a real, non-uniform image.
    const TL: [u8; 4] = [230, 20, 230, 255];
    const TR: [u8; 4] = [20, 230, 230, 255];
    const BL: [u8; 4] = [240, 140, 20, 255];
    const BR: [u8; 4] = [250, 250, 250, 255];

    // Materials (indices): 0 tinted-solid, 1 tiled-quad, 2 no-texture-coloured,
    // 3 cutoff-solid (all eligible), 4 unloaded (INELIGIBLE leftover).
    let materials = [
        // 0: non-white base_color over a solid RED albedo => tinted red.
        MaterialSpec {
            albedo: Albedo::Solid(RED),
            base_color: [0.4, 0.7, 1.0, 1.0],
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            alpha_mode: acacia_material::AlphaMode::Opaque,
        },
        // 1: 2x2 albedo with non-identity tiling + offset (white base colour so
        // the sampled texels show through).
        MaterialSpec {
            albedo: Albedo::Quad([TL, TR, BL, BR]),
            base_color: [1.0, 1.0, 1.0, 1.0],
            tiling: [2.0, 2.0],
            offset: [0.25, 0.5],
            alpha_mode: acacia_material::AlphaMode::Opaque,
        },
        // 2: NO texture, coloured base_color => flat colour (has_texture = 0).
        MaterialSpec {
            albedo: Albedo::None,
            base_color: [0.2, 0.9, 0.35, 1.0],
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            alpha_mode: acacia_material::AlphaMode::Opaque,
        },
        // 3: alpha-CUTOFF over a solid BLUE albedo. Albedo alpha is 1.0 > 0.5,
        // so nothing is discarded -- but the draw uses the cutoff path and its
        // params carry alpha_cutoff = 0.5, proving cutoff materials are eligible
        // and reproduced.
        MaterialSpec {
            albedo: Albedo::Solid(BLUE),
            base_color: [1.0, 1.0, 1.0, 1.0],
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            alpha_mode: acacia_material::AlphaMode::Cutoff(0.5),
        },
        // 4: INELIGIBLE leftover -- albedo never loads, tinted base_color so its
        // legacy (white-fallback, has_texture = 0) output is a distinct colour.
        MaterialSpec {
            albedo: Albedo::Unloaded,
            base_color: [0.9, 0.2, 0.7, 1.0],
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            alpha_mode: acacia_material::AlphaMode::Opaque,
        },
    ];

    // Four eligible draws (one per varied material) on a non-overlapping grid,
    // mixing both meshes; one ineligible leftover; one culled (eligible
    // material) far outside the frustum.
    let eligible: [SceneItem; 4] = [
        SceneItem {
            mesh: 0,
            material: 0,
            position: Vec3::new(-1.6, 1.2, 0.0),
        }, // small tinted-solid
        SceneItem {
            mesh: 1,
            material: 1,
            position: Vec3::new(0.0, 1.2, 0.0),
        }, // large tiled-quad
        SceneItem {
            mesh: 0,
            material: 2,
            position: Vec3::new(1.6, 1.2, 0.0),
        }, // small no-texture
        SceneItem {
            mesh: 1,
            material: 3,
            position: Vec3::new(-1.6, -1.2, 0.0),
        }, // large cutoff
    ];
    let ineligible = SceneItem {
        mesh: 1,
        material: 4,
        position: Vec3::new(0.0, -1.2, 0.0),
    };
    let culled = SceneItem {
        mesh: 0,
        material: 0,
        position: Vec3::new(100.0, 0.0, 0.0),
    };
    let mut items: Vec<SceneItem> = eligible.to_vec();
    items.push(ineligible);
    items.push(culled);

    let view_proj = scene_view_proj();

    let Some(legacy) = render_scene(&items, &materials, false) else {
        return;
    };
    let Some(gpu_driven) = render_scene(&items, &materials, true) else {
        return;
    };

    let width = VIEW_WIDTH;
    let height = VIEW_HEIGHT;
    let at = |pixels: &[u8], x: u32, y: u32| -> [u8; 4] {
        let i = ((y * width + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    let project = |world_pos: Vec3| -> (u32, u32) {
        let clip = view_proj * world_pos.extend(1.0);
        let ndc = clip.truncate() / clip.w;
        let sx = ((ndc.x * 0.5 + 0.5) * width as f32).round() as i32;
        let sy = ((0.5 - ndc.y * 0.5) * height as f32).round() as i32;
        (
            sx.clamp(0, width as i32 - 1) as u32,
            sy.clamp(0, height as i32 - 1) as u32,
        )
    };

    let clear_rgba = [
        (CLEAR_COLOR.r * 255.0).round() as u8,
        (CLEAR_COLOR.g * 255.0).round() as u8,
        (CLEAR_COLOR.b * 255.0).round() as u8,
        255,
    ];

    // --- Each eligible (GPU-driven) instance is covered and MATCHES legacy
    // there. These went through the bindless batch with per-material params in
    // the flag-on render; matching legacy proves each param dimension
    // (base_color / tiling+offset / has_texture=0 / cutoff) reproduced exactly.
    let mut seen: Vec<[u8; 4]> = Vec::new();
    for item in &eligible {
        let (sx, sy) = project(item.position);
        let px = at(&gpu_driven, sx, sy);
        assert!(
            !channels_close(px, clear_rgba, 6),
            "eligible varied instance (mesh {}, material {}) at ({sx},{sy}) should be covered, got {px:?}",
            item.mesh,
            item.material
        );
        assert_eq!(
            px,
            at(&legacy, sx, sy),
            "eligible varied instance (mesh {}, material {}) at ({sx},{sy}) must match legacy",
            item.mesh,
            item.material
        );
        seen.push(px);
    }
    // The four varied materials should not all collapse to one colour (they use
    // genuinely different params); at least two distinct centre colours.
    let distinct = seen.iter().any(|a| !channels_close(*a, seen[0], 12));
    assert!(
        distinct,
        "varied eligible instances should show distinct colours, got {seen:?}"
    );

    // --- The tiled-quad instance (material 1) samples a non-uniform 2x2 albedo
    // with tiling/offset; confirm its centre is non-clear and matches legacy
    // (already covered above) -- the byte-equality is the real proof the tiling
    // path is identical between legacy group-3 and bindless.
    let (qx, qy) = project(eligible[1].position);
    assert_eq!(
        at(&gpu_driven, qx, qy),
        at(&legacy, qx, qy),
        "tiled-quad instance must match legacy at its centre"
    );

    // --- The INELIGIBLE leftover is covered (non-clear) in both and matches
    // legacy (it rendered via the legacy leftover loop in the flag-on pass).
    let (ix, iy) = project(ineligible.position);
    assert!(
        !channels_close(at(&gpu_driven, ix, iy), clear_rgba, 6),
        "ineligible (unloaded-albedo) leftover at ({ix},{iy}) should be covered, got {:?}",
        at(&gpu_driven, ix, iy)
    );
    assert_eq!(
        at(&gpu_driven, ix, iy),
        at(&legacy, ix, iy),
        "ineligible leftover at ({ix},{iy}) must render identically (legacy path) in both renders"
    );

    // --- The culled instance's projected centre is clear in BOTH images.
    let (cx, cy) = project(culled.position);
    assert!(
        channels_close(at(&legacy, cx, cy), clear_rgba, 6)
            && channels_close(at(&gpu_driven, cx, cy), clear_rgba, 6),
        "culled instance at ({cx},{cy}) should be clear in both images"
    );

    // --- Bounded non-clear coverage in the GPU-driven image.
    let covered = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .filter(|&(x, y)| !channels_close(at(&gpu_driven, x, y), clear_rgba, 6))
        .count();
    assert!(
        covered > 0 && (covered as u32) < width * height,
        "GPU-driven varied image should have bounded non-clear coverage, got {covered}/{}",
        width * height
    );

    // --- THE equivalence assertion: byte-for-byte identical framebuffers across
    // the all-legacy render and the (GPU-driven varied-eligible + legacy
    // leftover) render.
    assert_eq!(
        legacy.len(),
        gpu_driven.len(),
        "framebuffer sizes must match"
    );
    let mut first_diff: Option<(u32, u32, [u8; 4], [u8; 4])> = None;
    let mut diff_count = 0u64;
    for y in 0..height {
        for x in 0..width {
            let a = at(&legacy, x, y);
            let b = at(&gpu_driven, x, y);
            if a != b {
                diff_count += 1;
                if first_diff.is_none() {
                    first_diff = Some((x, y, a, b));
                }
            }
        }
    }
    assert!(
        first_diff.is_none(),
        "live varied-material legacy vs GPU-driven differ at {diff_count} pixel(s); first at {:?} \
         (legacy={:?}, gpu_driven={:?})",
        first_diff.map(|d| (d.0, d.1)),
        first_diff.map(|d| d.2),
        first_diff.map(|d| d.3),
    );

    eprintln!(
        "production_gpu_driven_equivalence_live (varied): legacy == gpu_driven, \
         4 varied eligible (tint / tiling+offset / no-texture / cutoff) batched + \
         1 ineligible (unloaded) leftover, 1 culled, {covered} covered px, ran in {:.2?}",
        start.elapsed()
    );
}

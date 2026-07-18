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

#[path = "production_gpu_driven_equivalence_live/baseline.rs"]
mod baseline;
#[path = "production_gpu_driven_equivalence_live/mixed.rs"]
mod mixed;
#[path = "production_gpu_driven_equivalence_live/varied_params.rs"]
mod varied_params;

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

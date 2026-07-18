//! FULL-PIPELINE GPU-driven LIT equivalence guard (slice 5).
//!
//! The lit sibling of `production_gpu_driven_equivalence_live`. It drives the
//! **live production path** for the LIT (Blinn-Phong) forward pass: a real ECS
//! `World` with real components + a real `Camera3D` + real `DirectionalLight` /
//! `PointLight`s, the real `UnlitPlugin` + `LitPlugin` schedule (which adds the
//! `build_gpu_driven_lit_batches` producer), and the real `RenderPipeline`
//! features (`UnlitGpuCullFeature` + `LitGpuCullFeature` + `OpaqueUnlitFeature`,
//! whose lit sub-pass hosts the GPU-driven lit draw branch).
//!
//! Scope (slice 5): NON-Forward+ only. The lit GPU-driven path is bindless-only
//! and reproduces per-material `base_color` / `tiling` / `offset` / `alpha_cutoff`
//! / `shininess` / `has_texture` via the group-6 `MaterialParams`, so the
//! Blinn-Phong output is byte-identical to the legacy group-3 lit fragment.
//!
//! Two tests:
//!   1. `live_legacy_and_gpu_driven_lit_are_pixel_identical` -- several lit
//!      instances with VARIED `LitMaterial`s (base_color / shininess / tiling /
//!      textured + untextured + cutoff) at non-overlapping in-frustum positions,
//!      plus one culled, lit by a directional + a point light. Rendered flag-OFF
//!      (legacy lit) vs flag-ON (GPU-driven lit) -- BYTE-FOR-BYTE identical.
//!   2. `live_lit_and_unlit_gpu_driven_coexist_pixel_identical` -- a scene with
//!      BOTH eligible unlit (GPU-driven) AND lit draws, `GpuDrivenUnlitConfig`
//!      ON. The unlit draws claim the shared cull, so the lit draws render via
//!      the legacy lit sub-pass (mutual exclusion). All-legacy vs the coexisting
//!      render must be byte-identical -- this pins the slice-3 fall-through (that
//!      enabling GPU-driven unlit does NOT drop the lit sub-pass).
//!
//! (The Forward+ fallback and the unlit/lit mutual exclusion are unit-tested in
//! `gpu_driven_lit`'s module tests, which need no GPU.)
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
    GpuDrivenLitConfig, GpuDrivenUnlitConfig, LitMaterial, OpaqueUnlitFeature, UnlitMaterial,
};
use acacia_mesh::{BoundingBox, Mesh, VertexFormat};
use acacia_render::camera::{Camera3D, Projection};
use acacia_render::components::{MaterialId, MeshFilter, MeshRenderer};
use acacia_render::graph::RenderGraph;
use acacia_render::light::{DirectionalLight, PointLight};
use acacia_render::{RenderFeature, RenderTargetSettings};
use glam::{Mat4, Quat, Vec3};

#[path = "production_gpu_driven_lit_equivalence/assertions.rs"]
mod assertions;
#[path = "production_gpu_driven_lit_equivalence/lit_equivalence.rs"]
mod lit_equivalence;
#[path = "production_gpu_driven_lit_equivalence/mixed_materials.rs"]
mod mixed_materials;

use assertions::{assert_byte_identical, pixel_helpers};

const VIEW_WIDTH: u32 = 128;
const VIEW_HEIGHT: u32 = 128;

/// Distinct albedos as 1x1 RGBA8 images.
const RED: [u8; 4] = [220, 30, 40, 255];
const BLUE: [u8; 4] = [30, 60, 220, 255];
/// Dark-blue clear colour, distinct from any lit quad output, so quad-vs-clear
/// is unambiguous.
const CLEAR_COLOR: wgpu::Color = wgpu::Color {
    r: 0.0,
    g: 0.0,
    b: 0.12,
    a: 1.0,
};

fn make_gpu() -> Option<GpuDevice> {
    match GpuDevice::new(None) {
        Ok(device) => Some(device),
        Err(_) => {
            eprintln!("skipping production_gpu_driven_lit_equivalence test: no adapter available");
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
/// visibly changes which texel a quad samples.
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
/// so the production material path resolves no GPU texture and the draw is
/// INELIGIBLE for the GPU-driven path (renders via the legacy leftover loop).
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
        label: Some("lit_equivalence_readback"),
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

/// How a material sources its albedo texture.
#[derive(Clone)]
enum Albedo {
    Solid([u8; 4]),
    Quad([[u8; 4]; 4]),
    None,
    Unloaded,
}

/// Which pipeline kind an entity's material uses.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Lit,
    Unlit,
}

/// One material the scene defines.
#[derive(Clone)]
struct MaterialSpec {
    kind: Kind,
    albedo: Albedo,
    base_color: [f32; 4],
    shininess: f32,
    tiling: [f32; 2],
    offset: [f32; 2],
    alpha_mode: acacia_material::AlphaMode,
}

impl MaterialSpec {
    /// A neutral lit material with the given solid albedo.
    fn lit_solid(albedo: [u8; 4]) -> Self {
        Self {
            kind: Kind::Lit,
            albedo: Albedo::Solid(albedo),
            base_color: [1.0, 1.0, 1.0, 1.0],
            shininess: 32.0,
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            alpha_mode: acacia_material::AlphaMode::Opaque,
        }
    }

    /// A neutral unlit material with the given solid albedo.
    fn unlit_solid(albedo: [u8; 4]) -> Self {
        Self {
            kind: Kind::Unlit,
            albedo: Albedo::Solid(albedo),
            base_color: [1.0, 1.0, 1.0, 1.0],
            shininess: 0.0,
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            alpha_mode: acacia_material::AlphaMode::Opaque,
        }
    }
}

/// One scene entity: which mesh, which material, world position.
#[derive(Clone, Copy)]
struct SceneItem {
    mesh: usize,
    material: usize,
    position: Vec3,
}

/// One light in the scene.
#[derive(Clone, Copy)]
enum LightSpec {
    Directional {
        dir: Vec3,
        color: Vec3,
        intensity: f32,
    },
    Point {
        position: Vec3,
        color: Vec3,
        intensity: f32,
        range: f32,
    },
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

/// Build the live `App`, populate it with the scene + lights, drive the real
/// PreRender systems via `App::update()` (no `FrameTarget`), then build the
/// unlit+lit forward graph directly from the live features and read back the
/// colour attachment.
fn render_scene(
    items: &[SceneItem],
    materials: &[MaterialSpec],
    lights: &[LightSpec],
    gpu_driven_lit: bool,
    gpu_driven_unlit: bool,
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
    app.add_resource(gpu);
    app.add_resource(BufferStore::new());
    app.add_resource(TextureStore::new());
    app.add_resource(BindGroupStore::new());
    app.add_resource(SamplerCache::new());
    app.add_resource(Tex2DRegistry::new());
    app.add_resource(target_settings);
    app.add_resource(GpuDrivenUnlitConfig {
        enabled: gpu_driven_unlit,
    });
    app.add_resource(GpuDrivenLitConfig {
        enabled: gpu_driven_lit,
    });

    app.add_plugin(acacia_render::RenderGraphPlugin);
    app.add_plugin(acacia_material::UnlitPlugin);
    app.add_plugin(acacia_material::LitPlugin);
    app.world
        .register_component::<GlobalTransform3D>("GlobalTransform3D");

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
            match spec.kind {
                Kind::Lit => store.insert(
                    *mid,
                    LitMaterial {
                        base_color: spec.base_color,
                        albedo_texture,
                        albedo_runtime_texture: None,
                        shininess: spec.shininess,
                        alpha_mode: spec.alpha_mode,
                        tiling: spec.tiling,
                        offset: spec.offset,
                    },
                ),
                Kind::Unlit => store.insert(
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
                ),
            }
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

    // Lights.
    for light in lights {
        let entity = app.world.spawn();
        match *light {
            LightSpec::Directional {
                dir,
                color,
                intensity,
            } => {
                // `prepare_lights` derives the world direction from the entity's
                // rotation applied to local +Z; build a rotation that maps +Z to
                // `dir` so the resulting GpuLight direction equals `dir`.
                let rotation = Quat::from_rotation_arc(Vec3::Z, dir.normalize());
                app.world.add_component(
                    entity,
                    DirectionalLight {
                        color,
                        intensity,
                        enabled: true,
                    },
                );
                app.world.add_component(
                    entity,
                    GlobalTransform3D {
                        position: Vec3::ZERO,
                        rotation,
                        scale: Vec3::ONE,
                    },
                );
            }
            LightSpec::Point {
                position,
                color,
                intensity,
                range,
            } => {
                app.world.add_component(
                    entity,
                    PointLight {
                        color,
                        intensity,
                        range,
                        enabled: true,
                    },
                );
                app.world.add_component(
                    entity,
                    GlobalTransform3D {
                        position,
                        rotation: Quat::IDENTITY,
                        scale: Vec3::ONE,
                    },
                );
            }
        }
    }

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

    // Drive the real PreRender producers (collect draw lists, instance extract,
    // prepare lights, build_gpu_driven_unlit_batches, build_gpu_driven_lit_batches).
    app.update();

    // Build the unlit+lit forward graph from the live features.
    let world = &mut app.world;
    let gpu_dev = world.remove_resource::<GpuDevice>().unwrap();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let mut textures = world.remove_resource::<TextureStore>().unwrap();
    let mut buffers = world.remove_resource::<BufferStore>().unwrap();
    let pipelines = PipelineCache::new();
    let bind_groups = world.remove_resource::<BindGroupStore>().unwrap();
    let samplers = world.remove_resource::<SamplerCache>().unwrap();

    let color_target = textures.create(
        &gpu_dev,
        &TextureDescriptor {
            label: "lit_equivalence_color",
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
    // The unlit cull must precede the unlit forward pass; the lit cull too. The
    // render graph topologically orders both cull compute passes before the
    // `unlit_forward` draw pass that reads their buffers, so registration order
    // here is irrelevant -- but we add the cull features first for clarity.
    acacia_material::UnlitGpuCullFeature.build(&mut graph, world);
    acacia_material::LitGpuCullFeature.build(&mut graph, world);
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
        .expect("live lit forward graph should execute");

    let pixels = read_rgba8(&gpu_dev, &textures, color_target, width, height);

    world.insert_resource(gpu_dev);
    world.insert_resource(textures);
    world.insert_resource(buffers);
    world.insert_resource(bind_groups);
    world.insert_resource(samplers);

    Some(pixels)
}

/// Assert the adapter advertises the bindless + multi-draw features, on a
/// throwaway device, so an unsupported adapter fails loudly rather than silently
/// passing a proof that never exercised the GPU-driven branch.
fn assert_bindless_features_or_skip() -> bool {
    let Some(probe) = make_gpu() else {
        return false;
    };
    let bindless_features = wgpu::Features::TEXTURE_BINDING_ARRAY
        | wgpu::Features::SAMPLED_TEXTURE_AND_STORAGE_BUFFER_ARRAY_NON_UNIFORM_INDEXING
        | wgpu::Features::PARTIALLY_BOUND_BINDING_ARRAY;
    assert!(
        probe.features().contains(bindless_features),
        "expected bindless features for the GPU-driven lit path"
    );
    assert!(
        probe.supports_multi_draw_indirect(),
        "expected multi-draw indirect support for the multi-batch GPU-driven lit draw"
    );
    true
}

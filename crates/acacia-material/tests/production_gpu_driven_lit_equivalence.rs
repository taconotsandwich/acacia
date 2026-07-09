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

/// Pixel-accessor + projector closures bound to the scene's view-projection.
fn pixel_helpers() -> (
    impl Fn(&[u8], u32, u32) -> [u8; 4],
    impl Fn(Vec3) -> (u32, u32),
    [u8; 4],
) {
    let width = VIEW_WIDTH;
    let height = VIEW_HEIGHT;
    let view_proj = scene_view_proj();
    let at = move |pixels: &[u8], x: u32, y: u32| -> [u8; 4] {
        let i = ((y * width + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    let project = move |world_pos: Vec3| -> (u32, u32) {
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
    (at, project, clear_rgba)
}

/// Byte-for-byte framebuffer equality with a helpful first-diff message.
fn assert_byte_identical(legacy: &[u8], other: &[u8], label: &str) {
    let width = VIEW_WIDTH;
    let height = VIEW_HEIGHT;
    assert_eq!(
        legacy.len(),
        other.len(),
        "{label}: framebuffer sizes match"
    );
    let at = |pixels: &[u8], x: u32, y: u32| -> [u8; 4] {
        let i = ((y * width + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    let mut first_diff: Option<(u32, u32, [u8; 4], [u8; 4])> = None;
    let mut diff_count = 0u64;
    for y in 0..height {
        for x in 0..width {
            let a = at(legacy, x, y);
            let b = at(other, x, y);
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
        "{label}: differ at {diff_count} pixel(s); first at {:?} (legacy={:?}, other={:?})",
        first_diff.map(|d| (d.0, d.1)),
        first_diff.map(|d| d.2),
        first_diff.map(|d| d.3),
    );
}

/// PRIMARY GUARDRAIL: several lit instances with VARIED LitMaterials at
/// non-overlapping in-frustum positions (+ one culled), lit by a directional +
/// a point light. Legacy lit vs GPU-driven lit must be BYTE-FOR-BYTE identical.
#[test]
fn live_legacy_and_gpu_driven_lit_are_pixel_identical() {
    if !assert_bindless_features_or_skip() {
        return;
    }
    let start = std::time::Instant::now();

    // A 2x2 albedo with four distinct texels so tiling/offset select texels.
    const TL: [u8; 4] = [230, 20, 230, 255];
    const TR: [u8; 4] = [20, 230, 230, 255];
    const BL: [u8; 4] = [240, 140, 20, 255];
    const BR: [u8; 4] = [250, 250, 250, 255];

    // Five eligible lit materials exercising every per-material param:
    //   0 tinted-solid (non-white base_color, high shininess),
    //   1 tiled-quad (2x2 albedo, non-identity tiling+offset, low shininess),
    //   2 no-texture coloured (has_texture = 0),
    //   3 cutoff-solid (alpha 1.0 > cutoff 0.5; proves cutoff reproduced),
    //   4 INELIGIBLE leftover (albedo never loads => legacy lit loop).
    let materials = [
        MaterialSpec {
            kind: Kind::Lit,
            albedo: Albedo::Solid(RED),
            base_color: [0.4, 0.7, 1.0, 1.0],
            shininess: 96.0,
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            alpha_mode: acacia_material::AlphaMode::Opaque,
        },
        MaterialSpec {
            kind: Kind::Lit,
            albedo: Albedo::Quad([TL, TR, BL, BR]),
            base_color: [1.0, 1.0, 1.0, 1.0],
            shininess: 8.0,
            tiling: [2.0, 2.0],
            offset: [0.25, 0.5],
            alpha_mode: acacia_material::AlphaMode::Opaque,
        },
        MaterialSpec {
            kind: Kind::Lit,
            albedo: Albedo::None,
            base_color: [0.2, 0.9, 0.35, 1.0],
            shininess: 32.0,
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            alpha_mode: acacia_material::AlphaMode::Opaque,
        },
        MaterialSpec {
            kind: Kind::Lit,
            albedo: Albedo::Solid(BLUE),
            base_color: [1.0, 1.0, 1.0, 1.0],
            shininess: 48.0,
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            alpha_mode: acacia_material::AlphaMode::Cutoff(0.5),
        },
        MaterialSpec {
            kind: Kind::Lit,
            albedo: Albedo::Unloaded,
            base_color: [0.9, 0.2, 0.7, 1.0],
            shininess: 32.0,
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            alpha_mode: acacia_material::AlphaMode::Opaque,
        },
    ];

    let eligible: [SceneItem; 4] = [
        SceneItem {
            mesh: 0,
            material: 0,
            position: Vec3::new(-1.6, 1.2, 0.0),
        },
        SceneItem {
            mesh: 1,
            material: 1,
            position: Vec3::new(0.0, 1.2, 0.0),
        },
        SceneItem {
            mesh: 0,
            material: 2,
            position: Vec3::new(1.6, 1.2, 0.0),
        },
        SceneItem {
            mesh: 1,
            material: 3,
            position: Vec3::new(-1.6, -1.2, 0.0),
        },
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

    // A directional light angled toward the quads (which face +Z) so the
    // specular half-vector term is non-trivial, plus a point light off to one
    // side so its per-pixel position/attenuation differs across the frame.
    let lights = [
        LightSpec::Directional {
            dir: Vec3::new(0.3, -0.4, -1.0),
            color: Vec3::new(1.0, 0.95, 0.9),
            intensity: 2.0,
        },
        LightSpec::Point {
            position: Vec3::new(2.0, 1.5, 3.0),
            color: Vec3::new(0.6, 0.8, 1.0),
            intensity: 60.0,
            range: 30.0,
        },
    ];

    let Some(legacy) = render_scene(&items, &materials, &lights, false, false) else {
        return;
    };
    let Some(gpu_driven) = render_scene(&items, &materials, &lights, true, false) else {
        return;
    };

    let (at, project, clear_rgba) = pixel_helpers();

    // Each eligible (GPU-driven) instance is covered and MATCHES legacy there.
    let mut seen: Vec<[u8; 4]> = Vec::new();
    for item in &eligible {
        let (sx, sy) = project(item.position);
        let px = at(&gpu_driven, sx, sy);
        assert!(
            !channels_close(px, clear_rgba, 6),
            "eligible lit instance (mesh {}, material {}) at ({sx},{sy}) should be covered, got {px:?}",
            item.mesh,
            item.material
        );
        assert_eq!(
            px,
            at(&legacy, sx, sy),
            "eligible lit instance (mesh {}, material {}) at ({sx},{sy}) must match legacy",
            item.mesh,
            item.material
        );
        seen.push(px);
    }
    // The varied materials must not all collapse to one colour.
    let distinct = seen.iter().any(|a| !channels_close(*a, seen[0], 12));
    assert!(
        distinct,
        "varied eligible lit instances should show distinct colours, got {seen:?}"
    );

    // The INELIGIBLE leftover is covered in both and matches legacy.
    let (ix, iy) = project(ineligible.position);
    assert!(
        !channels_close(at(&gpu_driven, ix, iy), clear_rgba, 6),
        "ineligible lit leftover at ({ix},{iy}) should be covered, got {:?}",
        at(&gpu_driven, ix, iy)
    );
    assert_eq!(
        at(&gpu_driven, ix, iy),
        at(&legacy, ix, iy),
        "ineligible lit leftover at ({ix},{iy}) must render identically (legacy path) in both"
    );

    // The culled instance's projected centre is clear in BOTH images.
    let (cx, cy) = project(culled.position);
    assert!(
        channels_close(at(&legacy, cx, cy), clear_rgba, 6)
            && channels_close(at(&gpu_driven, cx, cy), clear_rgba, 6),
        "culled lit instance at ({cx},{cy}) should be clear in both images"
    );

    // Bounded non-clear coverage in the GPU-driven image.
    let covered = (0..VIEW_HEIGHT)
        .flat_map(|y| (0..VIEW_WIDTH).map(move |x| (x, y)))
        .filter(|&(x, y)| !channels_close(at(&gpu_driven, x, y), clear_rgba, 6))
        .count();
    assert!(
        covered > 0 && (covered as u32) < VIEW_WIDTH * VIEW_HEIGHT,
        "GPU-driven lit image should have bounded non-clear coverage, got {covered}/{}",
        VIEW_WIDTH * VIEW_HEIGHT
    );

    assert_byte_identical(&legacy, &gpu_driven, "live lit legacy vs GPU-driven");

    eprintln!(
        "production_gpu_driven_lit_equivalence: legacy == gpu_driven, 4 varied eligible \
         (tint+shininess / tiling+offset / no-texture / cutoff) batched + 1 ineligible leftover, \
         1 culled, directional + point light, {covered} covered px, ran in {:.2?}",
        start.elapsed()
    );
}

/// COEXISTENCE (pins slice-3 fall-through): a scene with BOTH eligible unlit
/// (GPU-driven) AND lit draws, `GpuDrivenUnlitConfig` ON. The unlit GPU-driven
/// path claims the shared cull, so the lit draws render via the LEGACY lit
/// sub-pass (mutual exclusion). All-legacy vs (unlit-GPU-driven + lit-legacy)
/// must be byte-identical -- proving enabling GPU-driven unlit does NOT drop the
/// lit sub-pass, and the lit + unlit forward draws coexist in one pass.
#[test]
fn live_lit_and_unlit_gpu_driven_coexist_pixel_identical() {
    if !assert_bindless_features_or_skip() {
        return;
    }
    let start = std::time::Instant::now();

    // Materials: 0/1 eligible UNLIT (RED/BLUE), 2/3 LIT (RED/BLUE).
    let materials = [
        MaterialSpec::unlit_solid(RED),
        MaterialSpec::unlit_solid(BLUE),
        MaterialSpec::lit_solid(RED),
        MaterialSpec::lit_solid(BLUE),
    ];

    // Two eligible unlit draws (top row) + two lit draws (bottom row), all at
    // non-overlapping positions, plus one culled unlit far outside the frustum.
    let unlit_items: [SceneItem; 2] = [
        SceneItem {
            mesh: 0,
            material: 0,
            position: Vec3::new(-1.6, 1.2, 0.0),
        },
        SceneItem {
            mesh: 1,
            material: 1,
            position: Vec3::new(1.6, 1.2, 0.0),
        },
    ];
    let lit_items: [SceneItem; 2] = [
        SceneItem {
            mesh: 1,
            material: 2,
            position: Vec3::new(-1.6, -1.2, 0.0),
        },
        SceneItem {
            mesh: 0,
            material: 3,
            position: Vec3::new(1.6, -1.2, 0.0),
        },
    ];
    let culled = SceneItem {
        mesh: 0,
        material: 0,
        position: Vec3::new(100.0, 0.0, 0.0),
    };
    let mut items: Vec<SceneItem> = unlit_items.to_vec();
    items.extend_from_slice(&lit_items);
    items.push(culled);

    let lights = [LightSpec::Directional {
        dir: Vec3::new(0.0, 0.0, -1.0),
        color: Vec3::new(1.0, 1.0, 1.0),
        intensity: 1.5,
    }];

    // All-legacy reference.
    let Some(legacy) = render_scene(&items, &materials, &lights, false, false) else {
        return;
    };
    // Coexisting: unlit GPU-driven ON (claims cull), lit GPU-driven ON too (but
    // yields to unlit this frame and renders lit via the legacy sub-pass).
    let Some(coexist) = render_scene(&items, &materials, &lights, true, true) else {
        return;
    };

    let (at, project, clear_rgba) = pixel_helpers();

    // Every unlit instance is covered in the coexisting image and matches legacy.
    for item in &unlit_items {
        let (sx, sy) = project(item.position);
        assert!(
            !channels_close(at(&coexist, sx, sy), clear_rgba, 6),
            "unlit instance at ({sx},{sy}) should be covered in coexisting image, got {:?}",
            at(&coexist, sx, sy)
        );
        assert_eq!(
            at(&coexist, sx, sy),
            at(&legacy, sx, sy),
            "unlit (GPU-driven) instance at ({sx},{sy}) must match legacy"
        );
    }
    // Every lit instance is covered in the coexisting image and matches legacy
    // (the lit sub-pass still fired even though unlit went GPU-driven).
    for item in &lit_items {
        let (sx, sy) = project(item.position);
        assert!(
            !channels_close(at(&coexist, sx, sy), clear_rgba, 6),
            "lit instance at ({sx},{sy}) should be covered in coexisting image (legacy lit sub-pass), got {:?}",
            at(&coexist, sx, sy)
        );
        assert_eq!(
            at(&coexist, sx, sy),
            at(&legacy, sx, sy),
            "lit instance at ({sx},{sy}) must match legacy (lit sub-pass not dropped)"
        );
    }

    let (cx, cy) = project(culled.position);
    assert!(
        channels_close(at(&legacy, cx, cy), clear_rgba, 6)
            && channels_close(at(&coexist, cx, cy), clear_rgba, 6),
        "culled instance at ({cx},{cy}) should be clear in both images"
    );

    assert_byte_identical(
        &legacy,
        &coexist,
        "lit+unlit coexistence legacy vs GPU-driven",
    );

    eprintln!(
        "production_gpu_driven_lit_equivalence (coexist): all-legacy == \
         (unlit GPU-driven + lit legacy sub-pass), 2 unlit + 2 lit in-frustum, 1 culled, \
         ran in {:.2?}",
        start.elapsed()
    );
}

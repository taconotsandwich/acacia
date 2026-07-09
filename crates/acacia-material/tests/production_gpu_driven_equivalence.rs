//! Production GPU-driven unlit equivalence guard (slice 1).
//!
//! This is the correctness proof for routing the live unlit forward pass
//! through the GPU-driven batch path: the SAME multi-mesh, multi-material scene
//! rendered two ways must be pixel-identical.
//!
//!   (a) **Legacy** -- `gpu_driven_unlit = false`: each visible entity is a
//!       per-entity `DrawCommand` drawn with its own mesh + its own material
//!       bind group via the legacy `draw_indexed` loop in `OpaqueUnlitFeature`.
//!   (b) **GPU-driven** -- `gpu_driven_unlit = true`: the production
//!       `build_unlit_batches` builder groups the same visible draws into
//!       `(mesh, material)` batches, builds the unified vertex/index buffer +
//!       per-batch `MultiBatchArgs` + a per-instance `InstanceBuffer`
//!       (`mesh_id` = batch, `material_id` = bindless slot) + a
//!       `BindlessTextures` registry, a frustum-only multi-batch
//!       `GpuCullFeature` computes the per-batch survivor counts on the GPU, and
//!       the SAME `OpaqueUnlitFeature` draws every batch in ONE
//!       `multi_draw_indexed_indirect`, each instance sampling its own albedo
//!       from the bindless array.
//!
//! The scene: TWO distinct meshes (a small quad and a large quad), TWO distinct
//! materials with DIFFERENT albedo textures (RED vs BLUE), several instances
//! mixing mesh x material at distinct, non-overlapping in-frustum screen
//! positions, plus one instance far outside the frustum (so culling matters).
//! Non-overlapping placement makes the two paths' differing raster submission
//! order (per-entity draws vs. per-batch sub-draws) irrelevant, so the images
//! must match EXACTLY.
//!
//! Equivalence is asserted byte-for-byte over the whole framebuffer. The test
//! also asserts the GPU-driven image is non-trivial (covered pixels exist) and
//! that the culled instance's projected centre is the clear colour in BOTH
//! images.
//!
//! Skips cleanly when no GPU adapter is present. The bindless features
//! (TEXTURE_BINDING_ARRAY + non-uniform indexing + PARTIALLY_BOUND) must be
//! present for the GPU-driven multi-material path; the test asserts them so an
//! unsupported adapter fails loudly rather than silently skipping the proof.

use std::sync::OnceLock;

use acacia_core::AssetId;
use acacia_ecs::{GlobalTransform3D, World};
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, PipelineCache, SamplerCache, TextureDescriptor,
    TextureHandle, TexturePool, TextureStore,
};
use acacia_material::{
    build_unlit_batches, create_model_bind_group, create_model_bind_group_layout, AlphaMode,
    BindlessDraw, CameraUniformBuffer, CameraUniforms, DrawCommand, DrawLists, InstanceGpuBuffer,
    MaterialParams, MaterialPassBindGroups, MaterialPassMask, MaterialPipelineKind,
    OpaqueUnlitFeature, SortKey, UnlitBatchInput, UnlitMaterial, UnlitMaterialUniforms,
    UnlitPipelineRes,
};
use acacia_mesh::{BoundingBox, Mesh, VertexFormat};
use acacia_render::camera::{Camera3D, Projection};
use acacia_render::gpu_cull::GpuCullFeature;
use acacia_render::gpu_mesh::GpuMesh;
use acacia_render::graph::RenderGraph;
use acacia_render::{InstanceBuffer, MaterialId, RenderFeature, RenderTargetSettings};
use glam::{Mat4, Vec3};

const VIEW_WIDTH: u32 = 128;
const VIEW_HEIGHT: u32 = 128;

/// Distinct albedos for the two materials, written into 1x1 linear textures.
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
            eprintln!("skipping production_gpu_driven_equivalence test: no adapter available");
            None
        }
    })
    .as_ref()
}

/// A camera-facing quad (XY plane, +Z normal, CCW front face) of the given
/// half-size, centred at the origin in model space.
fn facing_quad(half: f32) -> Mesh {
    let positions = vec![
        [-half, -half, 0.0],
        [half, -half, 0.0],
        [half, half, 0.0],
        [-half, half, 0.0],
    ];
    let normals = vec![[0.0, 0.0, 1.0]; 4];
    let uvs = vec![[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
    let indices = vec![0u32, 1, 2, 2, 3, 0];
    Mesh {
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
    }
}

fn upload_mesh(gpu: &GpuDevice, buffers: &mut BufferStore, mesh: &Mesh) -> GpuMesh {
    let vertex_data = mesh.interleaved_vertex_data();
    let index_data = bytemuck::cast_slice::<u32, u8>(&mesh.indices);
    // COPY_SRC so build_unlit_batches can copy this geometry into its unified
    // vertex/index buffers; the legacy path binds these buffers directly.
    let vertex_buffer = buffers.create_init(
        gpu,
        "quad_vertex",
        &vertex_data,
        wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_SRC,
    );
    let index_buffer = buffers.create_init(
        gpu,
        "quad_index",
        index_data,
        wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_SRC,
    );
    GpuMesh {
        vertex_buffer,
        index_buffer,
        vertex_count: mesh.vertex_count() as u32,
        index_count: mesh.index_count() as u32,
        vertex_format: mesh.vertex_format,
    }
}

/// Create a 1x1 linear RGBA8 texture filled with `rgba`.
fn solid_texture(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    label: &str,
    rgba: [u8; 4],
) -> TextureHandle {
    let handle = textures.create(
        gpu,
        &TextureDescriptor {
            label,
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );
    textures
        .write(
            gpu,
            handle,
            &rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        )
        .unwrap();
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
        label: Some("equivalence_readback"),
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

/// One scene entity: which mesh (index into the mesh table), which material
/// (index into the material/texture table), and its world position.
#[derive(Clone, Copy)]
struct SceneItem {
    mesh: usize,
    material: usize,
    position: Vec3,
}

fn channels_close(a: [u8; 4], b: [u8; 4], tol: u8) -> bool {
    a[0].abs_diff(b[0]) <= tol
        && a[1].abs_diff(b[1]) <= tol
        && a[2].abs_diff(b[2]) <= tol
        && a[3].abs_diff(b[3]) <= tol
}

/// The fixed camera view-projection both renders use (camera at z=5 looking
/// down -Z, 60deg fov, square aspect). Exposed so the test can project world
/// positions to screen space for the coverage / culled-absence assertions.
fn scene_view_proj() -> Mat4 {
    let fov_y = std::f32::consts::FRAC_PI_3;
    let aspect = VIEW_WIDTH as f32 / VIEW_HEIGHT as f32;
    let view = Mat4::look_at_rh(Vec3::new(0.0, 0.0, 5.0), Vec3::ZERO, Vec3::Y);
    let proj = Mat4::perspective_rh(fov_y, aspect, 0.1, 100.0);
    proj * view
}

/// Render the scene once. `gpu_driven` selects the path; both build the SAME
/// meshes, textures, camera, and target format internally, so the only
/// difference is the draw submission path.
fn render_scene(gpu: &'static GpuDevice, items: &[SceneItem], gpu_driven: bool) -> Vec<u8> {
    let width = VIEW_WIDTH;
    let height = VIEW_HEIGHT;

    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let mut bind_groups = BindGroupStore::new();
    let mut samplers = SamplerCache::new();

    let target_settings = RenderTargetSettings {
        sample_count: 1,
        hdr_format: wgpu::TextureFormat::Rgba8Unorm,
        ..RenderTargetSettings::default()
    };

    // Camera3D looking down -Z at the origin (identity rotation => forward -Z).
    let cam_pos = Vec3::new(0.0, 0.0, 5.0);
    let fov_y = std::f32::consts::FRAC_PI_3;
    let aspect = width as f32 / height as f32;
    let view = Mat4::look_at_rh(cam_pos, Vec3::ZERO, Vec3::Y);
    let proj = Mat4::perspective_rh(fov_y, aspect, 0.1, 100.0);
    let view_proj = proj * view;

    let model_bg_layout = create_model_bind_group_layout(gpu, &mut bind_groups);
    let camera_ub = CameraUniformBuffer::new(gpu, &mut buffers, &mut bind_groups);
    camera_ub.upload(
        gpu,
        &buffers,
        &CameraUniforms {
            view: view.to_cols_array_2d(),
            proj: proj.to_cols_array_2d(),
            view_proj: view_proj.to_cols_array_2d(),
            inv_view_proj: view_proj.inverse().to_cols_array_2d(),
            camera_position: cam_pos.to_array(),
            near: 0.1,
            far: 100.0,
            _pad_before_vec3: [0.0; 3],
            _padding: [0.0; 4],
        },
    );

    let instance_gpu_buffer = InstanceGpuBuffer::new(gpu, &mut buffers, &mut bind_groups);
    let unlit_pipeline = UnlitPipelineRes::new(
        gpu,
        &mut bind_groups,
        camera_ub.layout,
        model_bg_layout,
        instance_gpu_buffer.bind_group_layout,
        &target_settings,
    );

    // Two distinct meshes (small + large quad), each with COPY_SRC vertex/index
    // buffers so the GPU-driven builder can unify them.
    let mut meshes = Vec::new();
    let half_extents = vec![0.30f32, 0.55f32];
    for &half in &half_extents {
        let mesh = facing_quad(half);
        meshes.push(upload_mesh(gpu, &mut buffers, &mesh));
    }

    // Two materials with distinct albedo textures (RED, BLUE). base_color is
    // white so the fragment output is the sampled texel verbatim through BOTH
    // paths (legacy `base_color * albedo`; bindless `base_color * bindless`).
    let red_tex = solid_texture(gpu, &mut textures, "equiv_red", RED);
    let blue_tex = solid_texture(gpu, &mut textures, "equiv_blue", BLUE);
    let albedos = vec![red_tex, blue_tex];

    let white = solid_texture(gpu, &mut textures, "equiv_white", [255, 255, 255, 255]);
    let sampler = samplers.get_or_create(gpu, &wgpu::SamplerDescriptor::default());

    // Legacy per-material bind groups: has_texture = 1 so each samples its own
    // albedo (matching the bindless path's per-instance sample).
    let mut material_bgs = Vec::new();
    for &albedo in &albedos {
        let uniforms = UnlitMaterialUniforms {
            base_color: [1.0, 1.0, 1.0, 1.0],
            tiling: [1.0, 1.0],
            offset: [0.0, 0.0],
            alpha_cutoff: 0.0,
            has_texture: 1,
            uv_rotation: 0.0,
            _padding: 0.0,
        };
        let (_buf, bg) = UnlitMaterial::create_bind_group_raw(
            gpu,
            &mut buffers,
            &mut bind_groups,
            &textures,
            &samplers,
            unlit_pipeline.material_bg_layout,
            &uniforms,
            albedo,
            sampler,
        );
        material_bgs.push(bg);
    }

    let white_view = textures.view(white).unwrap().clone();
    let _ = view_proj; // computed for documentation parity with scene_view_proj()

    // Output attachment the forward pass renders into (and we read back).
    let color_target = textures.create(
        gpu,
        &TextureDescriptor {
            label: "equivalence_color",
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

    // Build the per-entity draw commands (legacy) AND the batch builder inputs
    // (GPU-driven) from the same scene items.
    let mut draw_lists = DrawLists::new();
    let mut batch_inputs: Vec<UnlitBatchInput> = Vec::new();
    for item in items {
        let gpu_mesh = meshes[item.mesh].clone();
        let half = half_extents[item.mesh];
        let model = Mat4::from_translation(item.position);
        let radius = (half * half + half * half).sqrt();

        // Legacy binds the per-entity model matrix via its group-2 bind group,
        // so each entity needs its OWN model bind group carrying its transform
        // (a single shared identity bind group would stack every quad at the
        // origin). The GPU-driven path reads the matrix from the per-instance
        // record instead, so its placement comes from `model_matrix` below.
        let (_model_buffer, model_bind_group) =
            create_model_bind_group(gpu, &mut buffers, &mut bind_groups, model_bg_layout, &model);

        // Legacy: one DrawCommand per entity, drawn with its own material BG.
        draw_lists.unlit.push(DrawCommand {
            entity_index: 0,
            material_id: MaterialId(AssetId::NIL),
            gpu_mesh: gpu_mesh.clone(),
            vertex_buffer_override: None,
            model_matrix: model,
            bounds_center: item.position,
            bounds_radius: radius,
            material_bind_groups: MaterialPassBindGroups::for_passes(
                MaterialPassMask::FORWARD,
                material_bgs[item.material],
            ),
            model_bind_group,
            alpha_mode: AlphaMode::Opaque,
            pipeline_kind: MaterialPipelineKind::Unlit,
            material_passes: MaterialPassMask::FORWARD,
            casts_shadows: false,
            indirect_args_offset: None,
            sort_key: SortKey::default(),
            crossfade: false,
            double_sided: false,
        });

        // GPU-driven: one batch input per entity. mesh_key dedups the unified
        // batches; material_key dedups bindless slots.
        batch_inputs.push(UnlitBatchInput {
            mesh_key: item.mesh as u64,
            gpu_mesh,
            bounds_center: item.position.to_array(),
            bounds_radius: radius,
            model_matrix: model.to_cols_array_2d(),
            material_key: item.material as u64,
            albedo_texture: Some(albedos[item.material]),
            // Neutral textured material: white base colour, identity
            // tiling/offset, no cutoff, texture present.
            params: MaterialParams {
                has_texture: 1,
                ..MaterialParams::default()
            },
        });
    }

    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    let camera = Camera3D {
        projection: Projection::Perspective {
            fov_y,
            aspect,
            near: 0.1,
            far: 100.0,
        },
        priority: 0,
        enabled: true,
        ..Default::default()
    };
    let cam_transform = GlobalTransform3D {
        position: cam_pos,
        // Node forward is local +Z, so an identity-rotated camera at +z looks
        // away from the origin. Rotate 180 deg about Y so the frustum derived
        // from this transform looks back along -Z at the geometry, matching the
        // explicit look_at_rh view built for the camera uniform above.
        rotation: glam::Quat::from_rotation_y(std::f32::consts::PI),
        scale: Vec3::ONE,
    };
    let camera_entity = world.spawn();
    world.add_component(camera_entity, camera);
    world.add_component(camera_entity, cam_transform);

    world.insert_resource(target_settings);
    world.insert_resource(camera_ub);
    world.insert_resource(unlit_pipeline);
    world.insert_resource(instance_gpu_buffer);

    let mut graph = RenderGraph::new(width, height);

    if gpu_driven {
        // Build the production GPU-driven batch resources from the same scene.
        let batches = build_unlit_batches(&batch_inputs, gpu, &mut buffers, &textures, &white_view)
            .expect("scene has eligible unlit draws to batch");
        assert!(
            batches.ineligible.is_empty(),
            "all PositionNormalUv quads should be eligible for the GPU-driven path"
        );
        assert_eq!(
            batches.batch_count, 4,
            "2 meshes x 2 materials used = 4 (mesh, material) batches"
        );

        // Capture the cull config + required capacity before the batch fields
        // move into the world.
        let batches_cull = batches.cull;
        let batches_cull_capacity = batches.required_cull_capacity();

        // The legacy DrawLists still carries the shared material/vertex/index
        // bindings the GPU-driven branch reads (it finds a representative unlit
        // command for the material bind group). Keep it populated.
        world.insert_resource(draw_lists);
        world.insert_resource(batches.gpu_driven_draw);
        world.insert_resource(batches.multi_batch_args);
        world.insert_resource(batches.instances);
        world.insert_resource(batches.bindless_textures);
        world.insert_resource(BindlessDraw { enabled: true });

        // Size the cull's output buffers so every batch's visible_indices
        // segment (batch * max_per_batch + local) fits. The builder reports the
        // minimum capacity required.
        let cull = GpuCullFeature {
            max_instances: batches_cull_capacity.max(64),
            hiz_enabled: false,
            multi_batch: Some(batches_cull),
            two_phase: None,
        };
        cull.build(&mut graph, &world);
        graph.import_texture("hdr", color_target);
        graph.set_clear_color(CLEAR_COLOR);
        OpaqueUnlitFeature.build(&mut graph, &world);
        graph.set_output("hdr");
    } else {
        // Legacy: empty instance buffer (legacy path does not consume it for
        // draw counts), no GpuDrivenDraw resource -> per-entity draw loop runs.
        world.insert_resource(InstanceBuffer::new());
        world.insert_resource(draw_lists);
        graph.import_texture("hdr", color_target);
        graph.set_clear_color(CLEAR_COLOR);
        OpaqueUnlitFeature.build(&mut graph, &world);
        graph.set_output("hdr");
    }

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
        .expect("unlit forward graph should execute");

    read_rgba8(gpu, &textures, color_target, width, height)
}

#[test]
fn legacy_and_gpu_driven_unlit_are_pixel_identical() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    // The GPU-driven multi-material path needs the bindless features; assert
    // them up front so an unsupported adapter fails loudly.
    let bindless_features = wgpu::Features::TEXTURE_BINDING_ARRAY
        | wgpu::Features::SAMPLED_TEXTURE_AND_STORAGE_BUFFER_ARRAY_NON_UNIFORM_INDEXING
        | wgpu::Features::PARTIALLY_BOUND_BINDING_ARRAY;
    assert!(
        gpu.features().contains(bindless_features),
        "expected bindless features for the GPU-driven multi-material path"
    );
    assert!(
        gpu.supports_multi_draw_indirect(),
        "expected multi-draw indirect support for the multi-batch GPU-driven draw"
    );

    let start = std::time::Instant::now();

    // Compute the camera so we can pick in-frustum / out-of-frustum positions.
    // Vertical view half-extent at z=0 is 5 * tan(30deg) ~= 2.89 world units.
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
    // One instance far off to the right, well outside the frustum.
    let culled = SceneItem {
        mesh: 0,
        material: 0,
        position: Vec3::new(100.0, 0.0, 0.0),
    };

    let mut items: Vec<SceneItem> = in_frustum.to_vec();
    items.push(culled);

    let view_proj = scene_view_proj();

    let legacy = render_scene(gpu, &items, false);
    let gpu_driven = render_scene(gpu, &items, true);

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

    // --- Non-trivial: the GPU-driven image must not be all clear colour.
    let covered = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .filter(|&(x, y)| !channels_close(at(&gpu_driven, x, y), clear_rgba, 6))
        .count();
    assert!(
        covered > 0 && (covered as u32) < width * height,
        "GPU-driven image should have bounded non-clear coverage, got {covered}/{}",
        width * height
    );

    // --- Each in-frustum instance covers its projected centre with its albedo
    // in the GPU-driven image (sanity that the right material was sampled).
    for item in &in_frustum {
        let (sx, sy) = project(item.position);
        let px = at(&gpu_driven, sx, sy);
        let expected = if item.material == 0 { RED } else { BLUE };
        assert!(
            channels_close(px, expected, 6),
            "GPU-driven instance (mesh {}, material {}) at screen ({sx},{sy}) \
             should sample {expected:?}, got {px:?}",
            item.mesh,
            item.material
        );
    }

    // --- The culled instance's projected centre is the clear colour in BOTH
    // images (it must not be drawn on either path).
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
        "legacy vs GPU-driven differ at {diff_count} pixel(s); first at {:?} \
         (legacy={:?}, gpu_driven={:?})",
        first_diff.map(|d| (d.0, d.1)),
        first_diff.map(|d| d.2),
        first_diff.map(|d| d.3),
    );

    eprintln!(
        "production_gpu_driven_equivalence: legacy == gpu_driven, \
         {} in-frustum instances (2 meshes x 2 materials), 1 culled, \
         {covered} covered px, ran in {:.2?}",
        in_frustum.len(),
        start.elapsed()
    );
}

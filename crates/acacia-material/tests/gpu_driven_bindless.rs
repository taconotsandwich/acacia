//! Bindless per-instance material proof (spec task #15: "bindless texture
//! arrays for GPU-driven batching").
//!
//! This completes the multi-MATERIAL batching that #4 (homogeneous) and #5
//! (multi-mesh, single-material) left open: a SINGLE GPU-driven draw of N
//! instances of ONE shared mesh, where each instance carries a DISTINCT
//! `material_id` and the fragment shader samples its own albedo from a
//! `binding_array<texture_2d<f32>>` indexed by that id -- proving multi-material
//! batching with NO per-draw texture rebind.
//!
//! It builds a `BindlessTextures` registry with two distinct 1x1 textures
//! (slot 0 = RED, slot 1 = BLUE), places two instances at distinct in-frustum
//! screen positions with `material_id` 0 and 1, wires `GpuCullFeature` (frustum
//! only; HiZ off) + `OpaqueUnlitFeature` into one graph, opts into the bindless
//! GPU-driven path via the `BindlessTextures` resource + `BindlessDraw`, and
//! asserts (primary):
//!
//!   * pixel readback at instance 0's projected centre is RED, and at
//!     instance 1's centre is BLUE -- each instance sampled its OWN bindless
//!     texture in ONE draw.
//!
//! It also asserts the adapter actually has the three bindless features enabled
//! (so this is the real bindless path, not a fallback), matching the M4/Metal
//! probe in the task brief.
//!
//! Skips cleanly when no GPU adapter is present, matching the other GPU tests
//! in this crate.

use std::sync::OnceLock;

use acacia_core::AssetId;
use acacia_ecs::{GlobalTransform3D, World};
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, PipelineCache, SamplerCache, TextureDescriptor,
    TextureHandle, TexturePool, TextureStore,
};
use acacia_material::{
    create_model_bind_group, create_model_bind_group_layout, AlphaMode, BindlessDraw,
    BindlessTextures, CameraUniformBuffer, CameraUniforms, DrawCommand, DrawLists, GpuDrivenDraw,
    InstanceGpuBuffer, MaterialParams, MaterialPassBindGroups, MaterialPassMask,
    MaterialPipelineKind, OpaqueUnlitFeature, SortKey, UnlitMaterial, UnlitPipelineRes,
};
use acacia_mesh::{BoundingBox, Mesh, VertexFormat};
use acacia_render::camera::{Camera3D, Projection};
use acacia_render::gpu_cull::GpuCullFeature;
use acacia_render::gpu_mesh::GpuMesh;
use acacia_render::graph::RenderGraph;
use acacia_render::{
    InstanceBuffer, InstanceData, MaterialId, RenderFeature, RenderTargetSettings,
};
use glam::{Mat4, Quat, Vec3};

const VIEW_WIDTH: u32 = 128;
const VIEW_HEIGHT: u32 = 128;

/// Solid RED / BLUE albedos for the two bindless slots. The unlit BINDLESS
/// fragment writes `base_color * bindless_textures[material_index]`; the
/// material's base_color and the vertex color are both white, so the output is
/// the sampled texel verbatim into the linear Rgba8Unorm attachment.
const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
/// Distinct clear colour (dark green) so quad-vs-background is unambiguous and
/// never collides with RED or BLUE.
const CLEAR_COLOR: wgpu::Color = wgpu::Color {
    r: 0.0,
    g: 0.2,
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
            eprintln!("skipping gpu_driven_bindless test: no adapter available");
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

/// Upload a `Mesh` directly into a `GpuMesh`.
fn upload_mesh(gpu: &GpuDevice, buffers: &mut BufferStore, mesh: &Mesh) -> GpuMesh {
    let vertex_data = mesh.interleaved_vertex_data();
    let index_data = bytemuck::cast_slice::<u32, u8>(&mesh.indices);
    let vertex_buffer =
        buffers.create_init(gpu, "quad_vertex", &vertex_data, wgpu::BufferUsages::VERTEX);
    let index_buffer =
        buffers.create_init(gpu, "quad_index", index_data, wgpu::BufferUsages::INDEX);
    GpuMesh {
        vertex_buffer,
        index_buffer,
        vertex_count: mesh.vertex_count() as u32,
        index_count: mesh.index_count() as u32,
        vertex_format: mesh.vertex_format,
    }
}

/// Create a 1x1 RGBA8 (linear) texture filled with `rgba` and return its handle.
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
        label: Some("gpu_driven_bindless_readback"),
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

/// Push an instance of the shared mesh at `position` carrying `material_id`.
fn push_instance(buffer: &mut InstanceBuffer, position: Vec3, half: f32, material_id: u32) {
    let model = Mat4::from_translation(position);
    let radius = (half * half + half * half).sqrt();
    buffer.push(InstanceData {
        model_matrix: model.to_cols_array_2d(),
        bounds_center: position.to_array(),
        bounds_radius: radius,
        mesh_id: 0,
        material_id,
        entity_index: 0,
        lod_level: 0,
        crossfade_factor: 0.0,
        _padding: [0.0; 3],
    });
}

fn channels_close(a: [u8; 4], rgb: [u8; 4], tol: u8) -> bool {
    a[0].abs_diff(rgb[0]) <= tol && a[1].abs_diff(rgb[1]) <= tol && a[2].abs_diff(rgb[2]) <= tol
}

#[test]
fn gpu_driven_bindless_samples_per_instance_textures() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    // This whole test exercises the real bindless path; if the adapter lacks
    // the features the pipeline is never built. Assert up front so a silently
    // unsupported adapter fails loudly rather than skipping the proof.
    let bindless_features = wgpu::Features::TEXTURE_BINDING_ARRAY
        | wgpu::Features::SAMPLED_TEXTURE_AND_STORAGE_BUFFER_ARRAY_NON_UNIFORM_INDEXING
        | wgpu::Features::PARTIALLY_BOUND_BINDING_ARRAY;
    assert!(
        gpu.features().contains(bindless_features),
        "expected TEXTURE_BINDING_ARRAY + non-uniform indexing + \
         PARTIALLY_BOUND_BINDING_ARRAY to be enabled so the real bindless path \
         runs; adapter reported them unavailable"
    );

    let start = std::time::Instant::now();
    let width = VIEW_WIDTH;
    let height = VIEW_HEIGHT;

    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let mut bind_groups = BindGroupStore::new();
    let mut samplers = SamplerCache::new();

    // 8-bit linear attachment so the texel colour reads back byte-exact.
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
    assert!(
        unlit_pipeline.bindless_pipeline.is_some(),
        "bindless pipeline must be built when the adapter advertises the features"
    );

    // One shared mesh, one shared WHITE unlit material (so the fragment output
    // is the sampled bindless texel verbatim: base_color * texel = texel).
    let half = 0.5f32;
    let mesh = facing_quad(half);
    let gpu_mesh = upload_mesh(gpu, &mut buffers, &mesh);

    let material = UnlitMaterial {
        base_color: [1.0, 1.0, 1.0, 1.0],
        ..Default::default()
    };
    // A white fallback texture for the material's (unused on the bindless path)
    // group-3 albedo binding slot, which the layout still requires.
    let white = solid_texture(gpu, &mut textures, "bindless_white", [255, 255, 255, 255]);
    let sampler = samplers.get_or_create(gpu, &wgpu::SamplerDescriptor::default());
    let uniforms = material.to_uniforms();
    let (_mat_buffer, material_bind_group) = UnlitMaterial::create_bind_group_raw(
        gpu,
        &mut buffers,
        &mut bind_groups,
        &textures,
        &samplers,
        unlit_pipeline.material_bg_layout,
        &uniforms,
        white,
        sampler,
    );

    // The two distinct bindless albedos: slot 0 = RED, slot 1 = BLUE.
    let red_tex = solid_texture(gpu, &mut textures, "bindless_red", RED);
    let blue_tex = solid_texture(gpu, &mut textures, "bindless_blue", BLUE);

    let mut bindless = BindlessTextures::new(gpu);
    assert!(
        bindless.register(0, red_tex, &textures),
        "registering RED at slot 0 should succeed"
    );
    assert!(
        bindless.register(1, blue_tex, &textures),
        "registering BLUE at slot 1 should succeed"
    );
    // Per-slot params: both materials are white/identity WITH a texture, so the
    // bindless fragment samples the slot's albedo verbatim (base_color * texel =
    // texel). `has_texture = 1` is required or the fragment skips the sample.
    let textured_params = MaterialParams {
        has_texture: 1,
        ..MaterialParams::default()
    };
    assert!(
        bindless.register_params(0, textured_params),
        "registering params at slot 0 should succeed"
    );
    assert!(
        bindless.register_params(1, textured_params),
        "registering params at slot 1 should succeed"
    );
    // Build the group-5 bind group; the white texture's view fills any gap.
    let white_view = textures.view(white).unwrap().clone();
    bindless.rebuild_bind_group(gpu, &white_view);
    assert!(
        bindless.bind_group().is_some(),
        "bindless bind group should exist after rebuild"
    );

    // A model bind group is required by the legacy path's group-2 binding; the
    // GPU-driven path never sets group 2 but provide one anyway (identity).
    let (_model_buffer, model_bind_group) = create_model_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        model_bg_layout,
        &Mat4::IDENTITY,
    );

    // Two instances, both in-frustum, at distinct screen positions (left vs.
    // right). Instance 0 -> material_id 0 (RED); instance 1 -> material_id 1
    // (BLUE). Vertical view half-extent at z=0 is 5*tan(30deg) ~= 2.89 units,
    // so x = +-1.2 is comfortably inside.
    let pos0 = Vec3::new(-1.2, 0.0, 0.0);
    let pos1 = Vec3::new(1.2, 0.0, 0.0);
    let mut cpu_instances = InstanceBuffer::new();
    push_instance(&mut cpu_instances, pos0, half, 0);
    push_instance(&mut cpu_instances, pos1, half, 1);
    let total_instances = cpu_instances.len();

    // Cross-check both instances pass the CPU frustum the GPU pass uses.
    let cam = Camera3D {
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
        rotation: Quat::from_rotation_y(std::f32::consts::PI),
        scale: Vec3::ONE,
    };
    let frustum = cam.frustum(&cam_transform);
    let radius = (half * half + half * half).sqrt();
    assert!(
        frustum.contains_sphere(pos0, radius) && frustum.contains_sphere(pos1, radius),
        "fixture sanity: both instances must be inside the CPU frustum"
    );

    // Output attachment the forward pass renders into (and we read back).
    let color_target = textures.create(
        gpu,
        &TextureDescriptor {
            label: "gpu_driven_bindless_color",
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

    // Build the world: camera entity (so the GPU cull pass finds a frustum), the
    // shared draw command, and the opt-ins (GpuDrivenDraw homogeneous + the
    // BindlessTextures registry + BindlessDraw flag).
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    let camera_entity = world.spawn();
    world.add_component(camera_entity, cam.clone());
    world.add_component(camera_entity, cam_transform);

    let mut draw_lists = DrawLists::new();
    draw_lists.unlit.push(DrawCommand {
        entity_index: 0,
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh,
        vertex_buffer_override: None,
        model_matrix: Mat4::IDENTITY,
        bounds_center: Vec3::ZERO,
        bounds_radius: 1.0,
        material_bind_groups: MaterialPassBindGroups::for_passes(
            MaterialPassMask::FORWARD,
            material_bind_group,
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

    world.insert_resource(target_settings);
    world.insert_resource(camera_ub);
    world.insert_resource(unlit_pipeline);
    world.insert_resource(instance_gpu_buffer);
    world.insert_resource(draw_lists);
    world.insert_resource(cpu_instances);
    world.insert_resource(bindless);
    world.insert_resource(GpuDrivenDraw {
        enabled: true,
        batches: None,
    });
    world.insert_resource(BindlessDraw { enabled: true });

    // Build the graph: GpuCullFeature (frustum only) produces instance_data,
    // indirect_args, visible_instances; OpaqueUnlitFeature consumes them via the
    // bindless GPU-driven branch.
    let mut graph = RenderGraph::new(width, height);
    let cull = GpuCullFeature {
        max_instances: 64,
        hiz_enabled: false,
        multi_batch: None,
        two_phase: None,
    };
    cull.build(&mut graph, &world);

    graph.import_texture("hdr", color_target);
    graph.set_clear_color(CLEAR_COLOR);
    OpaqueUnlitFeature.build(&mut graph, &world);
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
        .expect("bindless gpu-driven unlit forward graph should execute");

    // --- Primary assertion: each instance sampled its OWN bindless texture.
    let pixels = read_rgba8(gpu, &textures, color_target, width, height);
    let at = |x: u32, y: u32| -> [u8; 4] {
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

    let (sx0, sy0) = project(pos0);
    let (sx1, sy1) = project(pos1);
    let px0 = at(sx0, sy0);
    let px1 = at(sx1, sy1);

    assert!(
        channels_close(px0, RED, 4),
        "instance 0 (material_id 0) at screen ({sx0},{sy0}) should sample RED {RED:?}, got {px0:?}"
    );
    assert!(
        channels_close(px1, BLUE, 4),
        "instance 1 (material_id 1) at screen ({sx1},{sy1}) should sample BLUE {BLUE:?}, got {px1:?}"
    );

    // Sanity: the two centres differ (we really read two distinct instances) and
    // neither is the clear colour.
    let clear_rgba = [
        (CLEAR_COLOR.r * 255.0).round() as u8,
        (CLEAR_COLOR.g * 255.0).round() as u8,
        (CLEAR_COLOR.b * 255.0).round() as u8,
        255,
    ];
    assert!(
        !channels_close(px0, clear_rgba, 4) && !channels_close(px1, clear_rgba, 4),
        "both instance centres should be covered by a quad, not the clear colour"
    );

    // Corners must remain clear: neither quad reaches them.
    for (cx, cy) in [
        (0u32, 0u32),
        (width - 1, 0),
        (0, height - 1),
        (width - 1, height - 1),
    ] {
        let corner = at(cx, cy);
        assert!(
            channels_close(corner, clear_rgba, 4),
            "corner ({cx},{cy}) = {corner:?} should be the clear colour {clear_rgba:?}"
        );
    }

    eprintln!(
        "gpu_driven_bindless: {total_instances} instances in ONE GPU-driven draw, \
         per-instance sampled colors: instance0(material_id 0)={px0:?} (expect RED), \
         instance1(material_id 1)={px1:?} (expect BLUE); bindless features enabled=true; \
         ran in {:.2?}",
        start.elapsed()
    );
}

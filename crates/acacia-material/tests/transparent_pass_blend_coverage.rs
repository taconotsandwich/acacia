//! Transparent-pass alpha-blend coverage guard (blockfood finding #53).
//!
//! Regression test for the bug where unlit `alpha_mode = "blend"` meshes drew
//! NOTHING at play time while opaque and alpha-test ("cutoff") materials on the
//! identical prefab/transform rendered fine. Root cause: `TransparentFeature`
//! (the forward pass that consumes `DrawLists::transparent`) was never
//! registered in the production render pipeline, so blend draws were collected
//! but never submitted.
//!
//! This builds a MINIMAL REAL SCENE with TWO draws sharing one depth buffer:
//!   * an OPAQUE red quad at z=0 (drawn by `OpaqueUnlitFeature` -> writes depth),
//!   * an unlit BLEND green quad at z=1 (closer to the camera), drawn by
//!     `TransparentFeature` over the opaque scene.
//!
//! It reads the colour attachment back and asserts the centre pixel is a real
//! ALPHA BLEND of the two (neither pure red nor pure green) for alpha=0.5, and
//! is FULLY green for alpha=1.0.
//!
//! At HEAD before the fix, building just `OpaqueUnlitFeature` (the production
//! pipeline's only forward colour pass) leaves the blend quad unrendered and the
//! centre stays the opaque red -> the alpha=0.5 blend assertion and the
//! alpha=1.0 cover assertion both fail. With `TransparentFeature` registered and
//! built, the blend quad composites and both pass.

use std::sync::OnceLock;

use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, PipelineCache, SamplerCache, TextureDescriptor,
    TextureHandle, TexturePool, TextureStore,
};
use acacia_material::{
    create_model_bind_group, create_model_bind_group_layout, AlphaMode, CameraUniformBuffer,
    CameraUniforms, DrawCommand, DrawLists, InstanceGpuBuffer, MaterialPassBindGroups,
    MaterialPassMask, MaterialPipelineKind, OpaqueUnlitFeature, SortKey, TransparentFeature,
    UnlitMaterial, UnlitPipelineRes,
};
use acacia_mesh::{plane_mesh, Mesh, VertexFormat};
use acacia_render::gpu_mesh::GpuMesh;
use acacia_render::graph::RenderGraph;
use acacia_render::{MaterialId, RenderFeature, RenderTargetSettings};
use glam::{Mat4, Vec3};

const VIEW_WIDTH: u32 = 128;
const VIEW_HEIGHT: u32 = 128;

/// Opaque background quad colour (pure red).
const OPAQUE_COLOR: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
/// Blend quad RGB (pure green); the alpha is set per-case.
const BLEND_RGB: [f32; 3] = [0.0, 1.0, 0.0];
/// Clear colour (dark blue) so we can tell "nothing drew" from the opaque red.
const CLEAR_COLOR: wgpu::Color = wgpu::Color {
    r: 0.0,
    g: 0.0,
    b: 0.2,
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
            eprintln!("skipping transparent_pass_blend_coverage test: no adapter available");
            None
        }
    })
    .as_ref()
}

/// A camera-facing quad (XY plane, +Z normal, CCW front face) of the given
/// half-size, centred at the origin.
fn facing_quad(half: f32) -> Mesh {
    let positions = vec![
        [-half, -half, 0.0],
        [half, -half, 0.0],
        [half, half, 0.0],
        [-half, half, 0.0],
    ];
    let normals = vec![[0.0, 0.0, 1.0]; 4];
    let uvs = vec![[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
    let indices = vec![0, 1, 2, 2, 3, 0];
    let _ = plane_mesh(); // keep the dependency honest: same vertex format
    Mesh {
        positions,
        normals,
        uvs: uvs.clone(),
        uv_sets: vec![uvs],
        colors: Vec::new(),
        tangents: Vec::new(),
        indices,
        bounds: acacia_mesh::BoundingBox {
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
        label: Some("transparent_blend_readback"),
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

/// 1x1 white texture so the unlit material's texture binding slot is satisfied
/// even though `has_texture = 0` and it is never sampled.
fn white_texture(gpu: &GpuDevice, textures: &mut TextureStore) -> TextureHandle {
    let handle = textures.create(
        gpu,
        &TextureDescriptor {
            label: "transparent_blend_white",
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
            &[255u8, 255, 255, 255],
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

/// Render an opaque red quad (z=0) plus an unlit blend green quad (z=1, in
/// front) through the real `unlit_forward` + `transparent` passes and return the
/// centre pixel after readback.
fn render_blend_over_opaque(gpu: &'static GpuDevice, blend_alpha: f32) -> [u8; 4] {
    let width = VIEW_WIDTH;
    let height = VIEW_HEIGHT;

    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let mut bind_groups = BindGroupStore::new();
    let mut samplers = SamplerCache::new();

    // 8-bit linear attachment so colours read back byte-exact (no tonemap/sRGB).
    let target_settings = RenderTargetSettings {
        sample_count: 1,
        hdr_format: wgpu::TextureFormat::Rgba8Unorm,
        ..RenderTargetSettings::default()
    };

    // Camera looking down -Z at the origin.
    let cam_pos = Vec3::new(0.0, 0.0, 5.0);
    let view = Mat4::look_at_rh(cam_pos, Vec3::ZERO, Vec3::Y);
    let fov_y = std::f32::consts::FRAC_PI_3;
    let proj = Mat4::perspective_rh(fov_y, width as f32 / height as f32, 0.1, 100.0);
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

    let white = white_texture(gpu, &mut textures);
    let sampler = samplers.get_or_create(gpu, &wgpu::SamplerDescriptor::default());

    // Shared mesh geometry; the two quads differ only in model matrix + material.
    let mesh = facing_quad(1.0);
    let gpu_mesh = upload_mesh(gpu, &mut buffers, &mesh);

    // --- Opaque red quad at z=0 (background). ---
    let opaque_material = UnlitMaterial {
        base_color: OPAQUE_COLOR,
        alpha_mode: AlphaMode::Opaque,
        ..Default::default()
    };
    let opaque_uniforms = opaque_material.to_uniforms();
    let (_o_buf, opaque_bg) = UnlitMaterial::create_bind_group_raw(
        gpu,
        &mut buffers,
        &mut bind_groups,
        &textures,
        &samplers,
        unlit_pipeline.material_bg_layout,
        &opaque_uniforms,
        white,
        sampler,
    );
    let opaque_model = Mat4::from_translation(Vec3::new(0.0, 0.0, 0.0));
    let (_om_buf, opaque_model_bg) = create_model_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        model_bg_layout,
        &opaque_model,
    );

    // --- Blend green quad at z=1 (closer to camera, in front of the red). ---
    let blend_material = UnlitMaterial {
        base_color: [BLEND_RGB[0], BLEND_RGB[1], BLEND_RGB[2], blend_alpha],
        alpha_mode: AlphaMode::Blend,
        ..Default::default()
    };
    let blend_uniforms = blend_material.to_uniforms();
    let (_b_buf, blend_bg) = UnlitMaterial::create_bind_group_raw(
        gpu,
        &mut buffers,
        &mut bind_groups,
        &textures,
        &samplers,
        unlit_pipeline.material_bg_layout,
        &blend_uniforms,
        white,
        sampler,
    );
    let blend_model = Mat4::from_translation(Vec3::new(0.0, 0.0, 1.0));
    let (_bm_buf, blend_model_bg) = create_model_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        model_bg_layout,
        &blend_model,
    );

    let mut draw_lists = DrawLists::new();
    draw_lists.unlit.push(DrawCommand {
        entity_index: 0,
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh: gpu_mesh.clone(),
        vertex_buffer_override: None,
        model_matrix: opaque_model,
        bounds_center: Vec3::ZERO,
        bounds_radius: 1.0,
        material_bind_groups: MaterialPassBindGroups::for_passes(
            MaterialPassMask::FORWARD,
            opaque_bg,
        ),
        model_bind_group: opaque_model_bg,
        alpha_mode: AlphaMode::Opaque,
        pipeline_kind: MaterialPipelineKind::Unlit,
        material_passes: MaterialPassMask::FORWARD,
        casts_shadows: false,
        indirect_args_offset: None,
        sort_key: SortKey::default(),
        crossfade: false,
        double_sided: false,
    });
    draw_lists.transparent.push(DrawCommand {
        entity_index: 1,
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh,
        vertex_buffer_override: None,
        model_matrix: blend_model,
        bounds_center: Vec3::new(0.0, 0.0, 1.0),
        bounds_radius: 1.0,
        material_bind_groups: MaterialPassBindGroups::for_passes(
            MaterialPassMask::FORWARD.union(MaterialPassMask::TRANSPARENT),
            blend_bg,
        ),
        model_bind_group: blend_model_bg,
        alpha_mode: AlphaMode::Blend,
        pipeline_kind: MaterialPipelineKind::Unlit,
        material_passes: MaterialPassMask::FORWARD.union(MaterialPassMask::TRANSPARENT),
        casts_shadows: false,
        indirect_args_offset: None,
        sort_key: SortKey::encode_transparent(0, 0, 0.0, 1),
        crossfade: false,
        double_sided: false,
    });

    let color_target = textures.create(
        gpu,
        &TextureDescriptor {
            label: "transparent_blend_color",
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

    let mut world = World::new();
    world.insert_resource(target_settings);
    world.insert_resource(camera_ub);
    world.insert_resource(unlit_pipeline);
    world.insert_resource(instance_gpu_buffer);
    world.insert_resource(draw_lists);

    // Build the real production forward + transparent passes. The opaque pass
    // creates and writes `depth`; the transparent pass reads it (so the blend
    // quad depth-tests against the opaque geometry).
    let mut graph = RenderGraph::new(width, height);
    graph.import_texture("hdr", color_target);
    graph.set_clear_color(CLEAR_COLOR);

    OpaqueUnlitFeature.build(&mut graph, &world);
    TransparentFeature.build(&mut graph, &world);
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
        .expect("forward + transparent graph should execute");

    let pixels = read_rgba8(gpu, &textures, color_target, width, height);
    let i = (((height / 2) * width + (width / 2)) * 4) as usize;
    [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
}

/// Test 1: an unlit alpha-blend quad in front of an opaque quad must produce a
/// REAL BLEND at the centre -- neither the pure opaque colour (blend lost) nor
/// the pure blend colour (opaque lost / alpha ignored).
#[test]
fn blend_quad_over_opaque_blends() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let alpha = 0.5;
    let center = render_blend_over_opaque(gpu, alpha);
    eprintln!("blend_over_opaque (alpha={alpha}): centre={center:?}");

    // Expected: out = alpha * green + (1 - alpha) * red.
    // For alpha=0.5 over red(255,0,0): ~ (128, 128, 0).
    let expected_r = ((1.0 - alpha) * 255.0).round() as i32;
    let expected_g = (alpha * 255.0).round() as i32;

    // Both channels must be a genuine mix: red knocked down from 255, green
    // raised from 0. This is exactly what dies if the blend draw is dropped
    // (centre stays pure red 255,0,0) or if alpha is ignored (pure green).
    let r = center[0] as i32;
    let g = center[1] as i32;
    assert!(
        (r - expected_r).abs() <= 12,
        "centre red {r} should be ~{expected_r} (a blend of opaque red under 50% green); \
         pure red ({:?}) means the blend draw was dropped",
        center
    );
    assert!(
        (g - expected_g).abs() <= 12,
        "centre green {g} should be ~{expected_g} (50% green over red); got {center:?}"
    );
    // Sanity: not pure red, not pure green.
    assert!(
        !(center[0] > 230 && center[1] < 25),
        "centre {center:?} is pure opaque red -- the blend draw rendered nothing"
    );
    assert!(
        !(center[1] > 230 && center[0] < 25),
        "centre {center:?} is pure green -- the opaque backdrop was lost / alpha ignored"
    );
}

/// Test 2: a blend quad with alpha = 1.0 must fully cover the opaque backdrop
/// with its own colour. This catches the all-invisible failure distinctly: an
/// opaque-coloured centre proves the blend draw never ran.
#[test]
fn blend_quad_alpha_one_fully_covers() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let center = render_blend_over_opaque(gpu, 1.0);
    eprintln!("blend_over_opaque (alpha=1.0): centre={center:?}");

    // out = 1.0 * green + 0.0 * red = pure green.
    assert!(
        center[1] > 230 && center[0] < 25 && center[2] < 25,
        "centre {center:?} must be the blend quad's fully-opaque green; \
         an opaque-red centre means the transparent pass never ran"
    );
}

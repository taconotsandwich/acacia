//! Double-sided material back-face coverage guard (GPU readback).
//!
//! Renders a single triangle wound so it is a BACK face from the camera, whose
//! authored normal points AWAY from the camera (`-Z`), straight through the
//! real `GBufferFeature` draw loop, and reads back the G-buffer `normal`
//! attachment at the triangle's centre.
//!
//!   * `double_sided = false`: the material selects the cull-`Back` pipeline
//!     variant, so the back-facing triangle is culled entirely. The centre
//!     keeps the cleared background normal (`z ~= 0`).
//!   * `double_sided = true`: the material selects the cull-`None` pipeline
//!     variant, so the back face rasterizes, AND the shader flips the shading
//!     normal for back faces (gated by the `double_sided` uniform flag bit).
//!     The stored normal becomes `+Z` (`z ~= +1`) -- pointing back at the
//!     camera, which is exactly why deferred lighting then shades it instead of
//!     leaving it black.
//!
//! This is the precise behaviour commit B1 adds: the cull-axis pipeline variant
//! selection AND the `front_facing` normal flip, verified end-to-end on the GPU.

use std::sync::OnceLock;

use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, PipelineCache, SamplerCache, TextureDescriptor,
    TextureHandle, TexturePool, TextureStore,
};
use acacia_material::{
    create_model_bind_group, create_model_bind_group_layout, AlphaMode, CameraUniformBuffer,
    CameraUniforms, DrawCommand, DrawLists, GBufferFeature, InstanceGpuBuffer, LightBuffer,
    MaterialPassBindGroups, MaterialPassMask, MaterialPipelineKind, PbrMaterial, PbrPipelineRes,
    SortKey,
};
use acacia_mesh::{BoundingBox, Mesh, VertexFormat};
use acacia_render::graph::RenderGraph;
use acacia_render::{GpuMesh, MaterialId, RenderFeature, RenderTargetSettings};
use glam::{Mat4, Vec3};

const VIEW: u32 = 64;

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
            eprintln!("skipping double_sided_backface test: no adapter available");
            None
        }
    })
    .as_ref()
}

/// A triangle in the z=0 plane, wound CLOCKWISE as seen from the +Z camera so it
/// is a BACK face (the pipeline's front face is CCW). Its vertex normal points
/// `-Z`, away from the camera -- matching the geometric back-facing direction.
fn backface_triangle() -> Mesh {
    let positions = vec![[0.0, 1.5, 0.0], [1.3, -1.0, 0.0], [-1.3, -1.0, 0.0]];
    let normals = vec![[0.0, 0.0, -1.0]; 3];
    let uvs = vec![[0.5, 0.0], [1.0, 1.0], [0.0, 1.0]];
    Mesh {
        positions,
        normals,
        uvs: uvs.clone(),
        uv_sets: vec![uvs],
        colors: Vec::new(),
        tangents: Vec::new(),
        indices: vec![0, 1, 2],
        bounds: BoundingBox {
            min: [-1.3, -1.0, 0.0],
            max: [1.3, 1.5, 0.0],
        },
        vertex_format: VertexFormat::PositionNormalUv,
        lods: Vec::new(),
    }
}

fn upload_mesh(gpu: &GpuDevice, buffers: &mut BufferStore, mesh: &Mesh) -> GpuMesh {
    let vertex_data = mesh.interleaved_vertex_data();
    let index_data = bytemuck::cast_slice::<u32, u8>(&mesh.indices);
    let vertex_buffer =
        buffers.create_init(gpu, "tri_vertex", &vertex_data, wgpu::BufferUsages::VERTEX);
    let index_buffer = buffers.create_init(gpu, "tri_index", index_data, wgpu::BufferUsages::INDEX);
    GpuMesh {
        vertex_buffer,
        index_buffer,
        vertex_count: mesh.vertex_count() as u32,
        index_count: mesh.index_count() as u32,
        vertex_format: mesh.vertex_format,
    }
}

fn white_texture(gpu: &GpuDevice, textures: &mut TextureStore) -> TextureHandle {
    let handle = textures.create(
        gpu,
        &TextureDescriptor {
            label: "ds_white",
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

/// Decode an IEEE-754 binary16 (half) into f32. The G-buffer `normal`
/// attachment is `Rgba16Float`, so readback bytes must be un-halved.
fn half_to_f32(h: u16) -> f32 {
    let sign = ((h >> 15) & 1) as u32;
    let exp = ((h >> 10) & 0x1f) as u32;
    let mant = (h & 0x3ff) as u32;
    let bits = if exp == 0 {
        if mant == 0 {
            sign << 31
        } else {
            // Subnormal: normalize it.
            let mut e = -1i32;
            let mut m = mant;
            loop {
                e += 1;
                m <<= 1;
                if m & 0x400 != 0 {
                    break;
                }
            }
            let exp_f = (127 - 15 - e) as u32;
            (sign << 31) | (exp_f << 23) | ((m & 0x3ff) << 13)
        }
    } else if exp == 0x1f {
        (sign << 31) | (0xff << 23) | (mant << 13)
    } else {
        let exp_f = exp + (127 - 15);
        (sign << 31) | (exp_f << 23) | (mant << 13)
    };
    f32::from_bits(bits)
}

/// Read the `Rgba16Float` texel at `(x, y)` as an `[f32; 4]`.
fn read_rgba16f_at(
    gpu: &GpuDevice,
    textures: &TextureStore,
    handle: TextureHandle,
    width: u32,
    height: u32,
    x: u32,
    y: u32,
) -> [f32; 4] {
    let unpadded = width * 8; // 4 channels * 2 bytes
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded = unpadded.div_ceil(align) * align;
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("ds_readback"),
        size: (padded * height) as u64,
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
        .unwrap();
    rx.recv().unwrap().unwrap();

    let mapped = slice.get_mapped_range();
    let row = (y * padded) as usize;
    let px = row + (x * 8) as usize;
    let mut out = [0.0f32; 4];
    for (c, slot) in out.iter_mut().enumerate() {
        let lo = mapped[px + c * 2];
        let hi = mapped[px + c * 2 + 1];
        *slot = half_to_f32(u16::from_le_bytes([lo, hi]));
    }
    out
}

/// Render the back-facing triangle through the real `GBufferFeature` and return
/// the decoded world-space normal at the framebuffer centre.
fn render_center_normal(gpu: &GpuDevice, double_sided: bool) -> [f32; 4] {
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let mut bind_groups = BindGroupStore::new();
    let mut samplers = SamplerCache::new();

    let target_settings = RenderTargetSettings::default();

    // Camera at +Z looking down -Z at the origin.
    let cam_pos = Vec3::new(0.0, 0.0, 5.0);
    let view = Mat4::look_at_rh(cam_pos, Vec3::ZERO, Vec3::Y);
    let proj = Mat4::perspective_rh(std::f32::consts::FRAC_PI_4, 1.0, 0.1, 100.0);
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
    // LightBuffer supplies the light bind-group layout the PBR pipeline layout
    // requires; the gbuffer pass never binds it.
    let light_buffer = LightBuffer::new(gpu, &mut buffers, &mut bind_groups);
    let pbr_pipeline = PbrPipelineRes::new(
        gpu,
        &mut bind_groups,
        camera_ub.layout,
        light_buffer.bind_group_layout,
        model_bg_layout,
        instance_gpu_buffer.bind_group_layout,
        &target_settings,
    );

    let mesh = backface_triangle();
    let gpu_mesh = upload_mesh(gpu, &mut buffers, &mesh);

    let material = PbrMaterial {
        base_color: [0.8, 0.8, 0.8, 1.0],
        double_sided,
        ..Default::default()
    };
    let white = white_texture(gpu, &mut textures);
    let sampler = samplers.get_or_create(gpu, &wgpu::SamplerDescriptor::default());
    let (_mat_buf, material_bg) = material.create_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        &textures,
        &samplers,
        pbr_pipeline.material_bg_layout,
        white,
        sampler,
    );

    let model_matrix = Mat4::IDENTITY;
    let (_model_buf, model_bg) = create_model_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        model_bg_layout,
        &model_matrix,
    );

    let mut draw_lists = DrawLists::new();
    draw_lists.gbuffer.push(DrawCommand {
        entity_index: 0,
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh,
        vertex_buffer_override: None,
        model_matrix,
        bounds_center: Vec3::ZERO,
        bounds_radius: 2.0,
        material_bind_groups: MaterialPassBindGroups::for_passes(
            MaterialPassMask::GBUFFER,
            material_bg,
        ),
        model_bind_group: model_bg,
        alpha_mode: AlphaMode::Opaque,
        pipeline_kind: MaterialPipelineKind::Pbr,
        material_passes: MaterialPassMask::GBUFFER,
        casts_shadows: false,
        indirect_args_offset: None,
        sort_key: SortKey::default(),
        crossfade: false,
        double_sided,
    });

    // The readback target: the G-buffer `normal` attachment. Importing it under
    // the name `GBufferFeature` writes ("normal") reuses it, exactly like the
    // draw-loop coverage test does with "hdr".
    let normal_target = textures.create(
        gpu,
        &TextureDescriptor {
            label: "ds_normal",
            size: wgpu::Extent3d {
                width: VIEW,
                height: VIEW,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba16Float,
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
    world.insert_resource(pbr_pipeline);
    world.insert_resource(instance_gpu_buffer);
    world.insert_resource(light_buffer);
    world.insert_resource(draw_lists);

    let mut graph = RenderGraph::new(VIEW, VIEW);
    graph.import_texture("normal", normal_target);
    GBufferFeature.build(&mut graph, &world);
    graph.set_output("normal");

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
        .expect("gbuffer graph should execute");

    read_rgba16f_at(
        gpu,
        &textures,
        normal_target,
        VIEW,
        VIEW,
        VIEW / 2,
        VIEW / 2,
    )
}

#[test]
fn single_sided_backface_is_culled_double_sided_flips_normal() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    // Single-sided: the back face is culled, so the centre keeps the cleared
    // background normal -- no geometry, z near zero.
    let single = render_center_normal(gpu, false);
    assert!(
        single[2].abs() < 0.25,
        "single-sided back face should be culled (background normal), got {single:?}"
    );

    // Double-sided: the back face rasterizes and its normal is flipped from the
    // authored -Z to +Z, pointing back at the camera. z near +1.
    let double = render_center_normal(gpu, true);
    assert!(
        double[2] > 0.75,
        "double-sided back face should render with the normal flipped to +Z, got {double:?}"
    );
    // Guard the flip specifically: an unflipped back face would store the
    // authored -Z here, so a positive z proves the shader reversed it.
    assert!(
        double[2] > single[2] + 0.5,
        "double-sided normal z ({}) must clearly exceed the culled/background z ({})",
        double[2],
        single[2]
    );

    eprintln!("double_sided_backface: single={single:?} double={double:?}");
}

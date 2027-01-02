use acacia_core::engine::ToGlam;
use std::f32::consts::PI;
use std::sync::{Arc, Mutex};

use acacia_app::{App, DefaultPlugins, FrameExecution};
use acacia_core::{AssetId, Color};
use acacia_ecs::WorldTransform3D;
use acacia_gpu::api::{Buffer, TexelCopyTextureInfo};
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_material::{MaterialStore, PbrMaterial, PbrPlugin, UnlitPlugin};
use acacia_post::AcaciaHiZBuildFeature;
use acacia_render::RenderPassEvent;
use acacia_render::camera::CameraClearMode;
use acacia_render::feature::AcaciaRenderFeature;
use acacia_render::{
    AcaciaRenderer, FrameTarget, FrameTargetDescriptor, ScreenSize, engine::RhiRenderGraph, hiz_mip_dims,
};
use acacia_render3d::{
    Camera3D, CameraLens, DrawIndexedIndirectArgs, MaterialId, MeshRenderer, ProjectionType, RenderPlugin3D,
};
use acacia_rhi::{
    BufferDataLayout, BufferDescriptor, BufferUsages, Extent3d, Origin3d, TextureAspect, TextureDescriptor,
    TextureDimension, TextureFormat, TextureUsages,
};
use acacia_shader::ShaderVariantCache;
use acacia_shader_groups::ShaderRegistry;
use acacia_shader_test_support::{loaded, shader_backend, shared_library};
use bytemuck::cast_slice;
use glam::{Mat4, Quat, Vec2, Vec3, Vec4};

const TWO_PHASE_SIZE: u32 = 128;

fn post_and_render3d_shaders(gpu: &GpuDevice) -> Arc<acacia_shader::ShaderLibrary> {
    let mut registry = ShaderRegistry::default();
    acacia_rendering_shader_aot::register(&mut registry);
    acacia_post_shader_aot::register(&mut registry);
    acacia_rendering3d_shader_aot::register(&mut registry);
    shared_library(&registry, shader_backend(gpu))
}

/// CPU reference matching `shaders/cull/hiz_test.wgsl` + `sample_hiz_max`.
fn cpu_hiz_occluded(
    center: Vec3,
    radius: f32,
    view_proj: Mat4,
    viewport: (u32, u32),
    mip_count: u32,
    pyramid: &[f32],
) -> bool {
    if radius <= 0.0 || mip_count == 0 {
        return false;
    }
    let row = |r: usize| Vec3::new(view_proj.x_axis[r], view_proj.y_axis[r], view_proj.z_axis[r]);
    let row0 = row(0);
    let row1 = row(1);
    let row2 = row(2);
    let row3 = row(3);

    let clip = view_proj * Vec4::new(center.x, center.y, center.z, 1.0);
    let min_w = clip.w - radius * row3.length();
    if min_w <= 0.0 {
        return false;
    }

    let ndc = clip.truncate() / clip.w;
    let half_ndc_x = radius * (row0 - ndc.x * row3).length() / min_w;
    let half_ndc_y = radius * (row1 - ndc.y * row3).length() / min_w;
    let center_uv = Vec2::new(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    let extent_uv = Vec2::new(half_ndc_x * 0.5, half_ndc_y * 0.5);
    let min_uv = (center_uv - extent_uv).clamp(Vec2::ZERO, Vec2::ONE);
    let max_uv = (center_uv + extent_uv).clamp(Vec2::ZERO, Vec2::ONE);
    let rect_size = max_uv - min_uv;
    if rect_size.x <= 0.0 || rect_size.y <= 0.0 {
        return false;
    }

    let vp = Vec2::new(viewport.0 as f32, viewport.1 as f32);
    let size_px = rect_size * vp;
    let max_dim = size_px.x.max(size_px.y);
    let selected_mip = if max_dim <= 1.0 {
        0
    } else {
        max_dim.log2().ceil().max(0.0) as u32
    };
    let mip = selected_mip.min(mip_count - 1);

    let mut offset = 0usize;
    for level in 0..mip {
        let (w, h) = hiz_mip_dims(viewport.0, viewport.1, level);
        offset += (w * h) as usize;
    }
    let (dims_x, dims_y) = hiz_mip_dims(viewport.0, viewport.1, mip);
    let px0_x = ((min_uv.x * vp.x).floor().max(0.0) as u32).min(viewport.0 - 1);
    let px0_y = ((min_uv.y * vp.y).floor().max(0.0) as u32).min(viewport.1 - 1);
    let px1_x = ((max_uv.x * vp.x).floor().max(0.0) as u32).min(viewport.0 - 1);
    let px1_y = ((max_uv.y * vp.y).floor().max(0.0) as u32).min(viewport.1 - 1);
    let x0 = (px0_x >> mip).min(dims_x - 1);
    let y0 = (px0_y >> mip).min(dims_y - 1);
    let x1 = (px1_x >> mip).min(dims_x - 1);
    let y1 = (px1_y >> mip).min(dims_y - 1);
    if x1 - x0 > 3 || y1 - y0 > 3 {
        return false;
    }
    let mut max_depth = 0.0f32;
    for y in y0..=y1 {
        for x in x0..=x1 {
            max_depth = max_depth.max(pyramid[offset + (y * dims_x + x) as usize]);
        }
    }

    let max_dz = radius * (row2 - ndc.z * row3).length() / min_w;
    let nearest_depth = (ndc.z - max_dz).clamp(0.0, 1.0);
    nearest_depth > max_depth
}

/// GPU readback proving `AcaciaHiZBuildFeature` computes conservative `max` depth across
/// odd viewport dimensions (`5x3`), folding trailing odd columns and rows.
pub fn hiz_pyramid_max_depth_reads_back_odd_dimensions(gpu: &GpuDevice) {
    let shaders = post_and_render3d_shaders(gpu);
    let mut world = acacia_ecs::World::new();
    world.insert_resource(ShaderVariantCache::new(shaders));

    let width = 5u32;
    let height = 3u32;
    let mut textures = TextureStore::new();
    let depth_tex = textures.create(
        gpu,
        &TextureDescriptor::new(
            Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::R32Float,
            TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        )
        .with_label("hiz_odd_depth_linear"),
    );

    let mut depth_values = vec![0.25f32; (width * height) as usize];
    depth_values[1] = 0.5; // (x=1, y=0) -> mip1(0, 0)
    depth_values[(2 * width + 4) as usize] = 0.75; // trailing odd corner (x=4, y=2) -> mip1(1, 0)
    gpu.write_texture(
        TexelCopyTextureInfo {
            texture: textures.texture(depth_tex).unwrap(),
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        cast_slice(&depth_values),
        BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: Some(height),
        },
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    )
    .unwrap();

    // 5x3 (15) + 2x1 (2) + 1x1 (1) = 18 f32s = 72 bytes.
    let readback = Arc::new(
        gpu.create_buffer(
            &BufferDescriptor::new(72, BufferUsages::MAP_READ | BufferUsages::COPY_DST).with_label("hiz_odd_readback"),
        )
        .unwrap(),
    );
    let readback_dst = Arc::clone(&readback);

    let mut graph = RhiRenderGraph::frame_scoped(width, height);
    graph.import_texture("depth_linear", depth_tex);
    acacia_render::engine::run_feature_passes(&AcaciaHiZBuildFeature::new(), &mut graph, &world);
    graph.add_compute_pass("readback_hiz", move |b| {
        let hiz_id = b.read_buffer("hiz_pyramid");
        b.set_side_effect();
        b.set_compute_execute(move |ctx, res| {
            let handle = res.allocations.buffer_handle(hiz_id).unwrap();
            let src = res.buffers.get(handle).unwrap();
            ctx.copy_buffer(src, 0, &readback_dst, 0, 72);
        });
    });

    graph
        .execute_with_world(
            gpu,
            &mut acacia_gpu::TexturePool::new(),
            &mut acacia_gpu::BufferPool::new(),
            &mut textures,
            &mut acacia_gpu::BufferStore::new(),
            &acacia_gpu::PipelineCache::new(),
            &acacia_gpu::BindGroupStore::new(),
            &acacia_gpu::SamplerCache::new(),
            &world,
        )
        .unwrap();

    let raw = pollster::block_on(gpu.read_buffer(&readback, 0..72, None)).unwrap();
    let pyramid: &[f32] = cast_slice(&raw);
    assert_eq!(pyramid.len(), 18);
    assert_eq!(&pyramid[..15], depth_values.as_slice(), "mip 0 must match input depth");
    assert_eq!(
        &pyramid[15..17],
        &[0.5, 0.75],
        "mip 1 must fold odd trailing column 4 and row 2 under conservative max"
    );
    assert_eq!(pyramid[17], 0.75, "mip 2 must carry the global max depth");
}

#[derive(Default)]
struct ReadbackSlot {
    phase1_args: Option<Buffer>,
    phase1_rejected: Option<Buffer>,
    phase2_args: Option<Buffer>,
    hiz_pyramid: Option<Buffer>,
    phase1_args_len: usize,
    phase2_args_len: usize,
    hiz_len: usize,
}

struct TwoPhaseProbeFeature {
    slot: Arc<Mutex<ReadbackSlot>>,
}

impl AcaciaRenderFeature for TwoPhaseProbeFeature {
    fn id(&self) -> &'static str {
        "test::two_phase_hiz_probe"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::DeferredLights)
    }

    fn order(&self) -> i32 {
        -100
    }

    fn name(&self) -> &str {
        "Two-Phase HiZ Probe"
    }

    fn description(&self) -> &str {
        "Copies phase-1/phase-2 indirect arguments, rejected count, and HiZ pyramid for readback"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, _world| {
            let has_p1 = graph.has_resource("opaque_indirect_args");
            let has_rej = graph.has_resource("opaque_hiz_phase2_input");
            let has_p2 = graph.has_resource("opaque_phase2_indirect_args");
            let has_hiz = graph.has_resource("hiz_pyramid");
            let slot = Arc::clone(&self.slot);
            graph.add_compute_pass("two_phase_hiz_probe", move |b| {
                let p1_id = has_p1.then(|| b.read_buffer("opaque_indirect_args"));
                let rej_id = has_rej.then(|| b.read_buffer("opaque_hiz_phase2_input"));
                let p2_id = has_p2.then(|| b.read_buffer("opaque_phase2_indirect_args"));
                let hiz_id = has_hiz.then(|| b.read_buffer("hiz_pyramid"));
                b.set_side_effect();
                b.set_compute_execute(move |ctx, res| {
                    let resolve = |id: Option<acacia_render::VirtualResourceId>| {
                        id.and_then(|id| res.allocations.buffer_handle(id))
                            .and_then(|h| res.buffers.get(h).ok())
                    };
                    let copy_into = |ctx: &mut acacia_render::ComputePassContext<'_>, src: &Buffer, label: &str| {
                        let dst = res
                            .gpu
                            .create_buffer(
                                &BufferDescriptor::new(src.size(), BufferUsages::MAP_READ | BufferUsages::COPY_DST)
                                    .with_label(label),
                            )
                            .unwrap();
                        ctx.copy_buffer(src, 0, &dst, 0, src.size());
                        dst
                    };
                    let mut guard = slot.lock().unwrap();
                    guard.phase1_args = resolve(p1_id).map(|src| {
                        guard.phase1_args_len = src.size() as usize / std::mem::size_of::<DrawIndexedIndirectArgs>();
                        copy_into(ctx, src, "probe_p1_args")
                    });
                    guard.phase1_rejected = resolve(rej_id).map(|src| {
                        let dst = res
                            .gpu
                            .create_buffer(
                                &BufferDescriptor::new(4, BufferUsages::MAP_READ | BufferUsages::COPY_DST)
                                    .with_label("probe_p1_rejected"),
                            )
                            .unwrap();
                        ctx.copy_buffer(src, 0, &dst, 0, 4);
                        dst
                    });
                    guard.phase2_args = resolve(p2_id).map(|src| {
                        guard.phase2_args_len = src.size() as usize / std::mem::size_of::<DrawIndexedIndirectArgs>();
                        copy_into(ctx, src, "probe_p2_args")
                    });
                    guard.hiz_pyramid = resolve(hiz_id).map(|src| {
                        guard.hiz_len = src.size() as usize / 4;
                        copy_into(ctx, src, "probe_hiz")
                    });
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for TwoPhaseProbeFeature {}

fn sum_indirect_instances(gpu: &GpuDevice, buf: &Buffer, count: usize) -> u32 {
    let bytes = pollster::block_on(gpu.read_buffer(buf, 0..buf.size(), None)).unwrap();
    let args: &[DrawIndexedIndirectArgs] = cast_slice(&bytes);
    args[..count].iter().map(|a| a.instance_count).sum()
}

fn read_u32_first(gpu: &GpuDevice, buf: &Buffer) -> u32 {
    let bytes = pollster::block_on(gpu.read_buffer(buf, 0..4, None)).unwrap();
    u32::from_le_bytes(bytes[..4].try_into().unwrap())
}

fn read_f32_vec(gpu: &GpuDevice, buf: &Buffer, len: usize) -> Vec<f32> {
    let bytes = pollster::block_on(gpu.read_buffer(buf, 0..buf.size(), None)).unwrap();
    let slice: &[f32] = cast_slice(&bytes);
    slice[..len].to_vec()
}

/// End-to-end two-phase HiZ readback test on Deferred: verifies phase-1 occlusion
/// culling, mid-frame HiZ rebuild, phase-2 disocclusion recovery against the CPU
/// reference, and loaded G-buffer pixel output.
pub fn two_phase_hiz_compaction_culls_occluded_and_recovers_disoccluded(gpu: &GpuDevice) {
    let shaders = post_and_render3d_shaders(gpu);
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    app.add_resource(ShaderVariantCache::new(shaders));
    acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
    app.add_plugin(RenderPlugin3D);
    acacia_post::install_fullscreen_pipelines(&mut app.world);
    app.add_plugin(UnlitPlugin);
    app.add_plugin(PbrPlugin);
    app.world.remove_resource::<acacia_loader::AssetServer>();
    app.add_resource(ScreenSize::new(TWO_PHASE_SIZE, TWO_PHASE_SIZE));
    assert!(
        app.world
            .resource_mut::<AcaciaRenderer>()
            .remove_feature("acacia::temporal_anti_aliasing")
    );
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");

    let probe_slot = Arc::new(Mutex::new(ReadbackSlot::default()));
    {
        let mut pipeline = app.world.resource_mut::<AcaciaRenderer>();
        assert!(pipeline.has_feature("acacia::deferred_lighting"));
        pipeline.add_feature(Box::new(TwoPhaseProbeFeature {
            slot: Arc::clone(&probe_slot),
        }));
    }
    acacia_render::config::assemble_default_renderers(&mut app.world).unwrap();

    let target = FrameTargetDescriptor::game_view(TWO_PHASE_SIZE, TWO_PHASE_SIZE)
        .with_debug_readback()
        .with_usage(TextureUsages::COPY_DST)
        .create(gpu, &mut app.world.resource_mut::<TextureStore>());
    app.add_resource(target.clone());

    let cube_mesh = acacia_mesh::primitives::cube_mesh();
    let base_radius = cube_mesh.bounds().half_extents().length();
    let mesh_handle = loaded(cube_mesh);

    let (mat_blue, mat_green, mat_red) = {
        let mut store = app.world.resource_mut::<MaterialStore>();
        let blue = MaterialId(AssetId::new());
        store.insert(
            blue,
            PbrMaterial::default()
                .with_base_color(Color::new(0.05, 0.1, 0.2, 1.0))
                .with_emissive_color([0.0, 0.05, 1.0])
                .with_emissive_strength(50_000.0),
        );
        let green = MaterialId(AssetId::new());
        store.insert(
            green,
            PbrMaterial::default()
                .with_base_color(Color::new(0.05, 0.2, 0.05, 1.0))
                .with_emissive_color([0.0, 1.0, 0.0])
                .with_emissive_strength(50_000.0),
        );
        let red = MaterialId(AssetId::new());
        store.insert(
            red,
            PbrMaterial::default()
                .with_base_color(Color::new(0.2, 0.05, 0.05, 1.0))
                .with_emissive_color([1.0, 0.0, 0.0])
                .with_emissive_strength(50_000.0),
        );
        (blue, green, red)
    };

    let camera = Camera3D::default()
        .with_projection_type(ProjectionType::Perspective)
        .with_aspect(1.0)
        .unwrap()
        .with_lens(
            CameraLens::default()
                .with_field_of_view(PI / 3.0)
                .with_near_clip(0.1)
                .with_far_clip(50.0),
        )
        .unwrap()
        .with_clear_mode(CameraClearMode::SolidColor)
        .with_clear_color(acacia_core::Color::BLACK);
    let cam_transform =
        acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 0.0, 6.0), Quat::from_rotation_y(PI), Vec3::ONE);
    let view_proj = (camera.view_matrix(&cam_transform) * camera.projection_matrix()).to_glam();
    let cam_entity = app.world.spawn();
    app.world.add_component(cam_entity, camera);
    app.world.add_component(cam_entity, cam_transform);

    let spawn_box = |world: &mut acacia_ecs::World, pos: Vec3, scale: Vec3, material: MaterialId| {
        let entity = world.spawn();
        world.add_component(
            entity,
            acacia_render3d::engine::mesh_filter_from_handle(mesh_handle.clone()),
        );
        world.add_component(
            entity,
            MeshRenderer::default()
                .with_material(material.into())
                .with_shadow_casting_mode(acacia_core::ShadowCastingMode::Off),
        );
        world.add_component(
            entity,
            acacia_ecs::engine::world_transform_3d(pos, Quat::IDENTITY, scale),
        );
        entity
    };

    let blocker_l_pos = Vec3::new(-1.6, 0.0, 2.0);
    let blocker_l_scale = Vec3::new(2.8, 2.8, 0.2);
    let occluded_l_pos = Vec3::new(-1.6, 0.0, -2.0);
    let occluded_l_scale = Vec3::new(0.4, 0.4, 0.2);
    let blocker_r_frame0_pos = Vec3::new(1.6, 0.0, 2.0);
    let blocker_r_frame0_scale = Vec3::new(2.8, 2.8, 0.2);
    let blocker_r_frame1_pos = Vec3::new(0.0, 1.8, 2.0);
    let blocker_r_frame1_scale = Vec3::new(0.8, 0.8, 0.2);
    let disoccluded_r_pos = Vec3::new(1.6, 0.0, -2.0);
    let disoccluded_r_scale = Vec3::new(0.4, 0.4, 0.2);

    let _blocker_l = spawn_box(&mut app.world, blocker_l_pos, blocker_l_scale, mat_blue);
    let _occluded_l = spawn_box(&mut app.world, occluded_l_pos, occluded_l_scale, mat_green);
    let blocker_r = spawn_box(&mut app.world, blocker_r_frame0_pos, blocker_r_frame0_scale, mat_blue);
    let _disoccluded_r = spawn_box(&mut app.world, disoccluded_r_pos, disoccluded_r_scale, mat_red);

    let sphere_radius = |scale: Vec3| base_radius * scale.max_element();
    let project_pixel = |pos: Vec3| -> (u32, u32) {
        let clip = view_proj * Vec4::new(pos.x, pos.y, pos.z, 1.0);
        let ndc = clip.truncate() / clip.w;
        let x = ((ndc.x * 0.5 + 0.5) * TWO_PHASE_SIZE as f32).floor() as u32;
        let y = ((0.5 - ndc.y * 0.5) * TWO_PHASE_SIZE as f32).floor() as u32;
        (x.min(TWO_PHASE_SIZE - 1), y.min(TWO_PHASE_SIZE - 1))
    };
    let px_right = project_pixel(disoccluded_r_pos);
    let px_left = project_pixel(blocker_l_pos);

    let read_px = |app: &App, (x, y): (u32, u32)| -> [u8; 4] {
        let textures = app.world.resource::<TextureStore>();
        let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
            gpu,
            textures.texture(target.texture).unwrap(),
            TWO_PHASE_SIZE,
            TWO_PHASE_SIZE,
        ));
        let off = ((y * TWO_PHASE_SIZE + x) * 4) as usize;
        [pixels[off], pixels[off + 1], pixels[off + 2], pixels[off + 3]]
    };

    // Frame 0: no prior HiZ history, all 4 objects draw in phase 1 and seed HiZ history.
    app.run_frame(FrameExecution::UpdateAndRender);
    app.world.resource::<FrameTarget>().render_result().unwrap();
    let frame0_hiz = {
        let guard = probe_slot.lock().unwrap();
        let p1_count = sum_indirect_instances(gpu, guard.phase1_args.as_ref().unwrap(), guard.phase1_args_len);
        assert_eq!(p1_count, 4, "frame 0 must draw every frustum-visible object in phase 1");
        assert!(
            guard.phase1_rejected.is_none(),
            "frame 0 must not run phase-1 HiZ reject"
        );
        assert!(guard.phase2_args.is_none(), "frame 0 must not run phase-2 compaction");
        read_f32_vec(gpu, guard.hiz_pyramid.as_ref().unwrap(), guard.hiz_len)
    };
    let right_f0 = read_px(&app, px_right);
    assert!(
        right_f0[2] > 150 && u16::from(right_f0[2]) > u16::from(right_f0[0]) * 2,
        "frame 0 right blocker must cover disoccluded target, got {right_f0:?}"
    );

    // Frame 1: move Blocker R out of the way; both back objects fail phase-1 HiZ against
    // frame 0's pyramid, then phase 2 recovers only Disoccluded R against the rebuilt HiZ.
    {
        let mut tr = app.world.get_mut::<WorldTransform3D>(blocker_r).unwrap();
        *tr = acacia_ecs::engine::world_transform_3d(
            blocker_r_frame1_pos,
            tr.rotation().to_glam(),
            blocker_r_frame1_scale,
        );
    }
    app.run_frame(FrameExecution::UpdateAndRender);
    app.world.resource::<FrameTarget>().render_result().unwrap();

    let mip_count = (TWO_PHASE_SIZE as f32).log2().floor() as u32 + 1;
    let objects_f1 = [
        ("blocker_l", blocker_l_pos, sphere_radius(blocker_l_scale)),
        ("occluded_l", occluded_l_pos, sphere_radius(occluded_l_scale)),
        ("blocker_r", blocker_r_frame1_pos, sphere_radius(blocker_r_frame1_scale)),
        ("disoccluded_r", disoccluded_r_pos, sphere_radius(disoccluded_r_scale)),
    ];
    let cpu_p1_occluded: Vec<&str> = objects_f1
        .iter()
        .filter(|(_, pos, r)| {
            cpu_hiz_occluded(
                *pos,
                *r,
                view_proj,
                (TWO_PHASE_SIZE, TWO_PHASE_SIZE),
                mip_count,
                &frame0_hiz,
            )
        })
        .map(|(name, _, _)| *name)
        .collect();
    assert_eq!(
        cpu_p1_occluded,
        vec!["occluded_l", "disoccluded_r"],
        "CPU reference phase 1 must occlude both back objects against frame 0 HiZ"
    );

    let (gpu_p1, gpu_rej, gpu_p2, frame1_hiz) = {
        let guard = probe_slot.lock().unwrap();
        let p1 = sum_indirect_instances(gpu, guard.phase1_args.as_ref().unwrap(), guard.phase1_args_len);
        let rej = read_u32_first(gpu, guard.phase1_rejected.as_ref().unwrap());
        let p2 = sum_indirect_instances(gpu, guard.phase2_args.as_ref().unwrap(), guard.phase2_args_len);
        let hiz = read_f32_vec(gpu, guard.hiz_pyramid.as_ref().unwrap(), guard.hiz_len);
        (p1, rej, p2, hiz)
    };
    let cpu_p2_recovered: Vec<&str> = objects_f1
        .iter()
        .filter(|(name, _, _)| cpu_p1_occluded.contains(name))
        .filter(|(_, pos, r)| {
            !cpu_hiz_occluded(
                *pos,
                *r,
                view_proj,
                (TWO_PHASE_SIZE, TWO_PHASE_SIZE),
                mip_count,
                &frame1_hiz,
            )
        })
        .map(|(name, _, _)| *name)
        .collect();
    assert_eq!(
        cpu_p2_recovered,
        vec!["disoccluded_r"],
        "CPU reference phase 2 must recover only disoccluded_r against rebuilt frame 1 HiZ"
    );

    assert_eq!(
        gpu_p1,
        (objects_f1.len() - cpu_p1_occluded.len()) as u32,
        "GPU phase-1 survivor count must match CPU reference"
    );
    assert_eq!(
        gpu_rej,
        cpu_p1_occluded.len() as u32,
        "GPU phase-1 HiZ rejected count must match CPU reference"
    );
    assert_eq!(
        gpu_p2,
        cpu_p2_recovered.len() as u32,
        "GPU phase-2 disocclusion recovery count must match CPU reference"
    );

    let right_f1 = read_px(&app, px_right);
    let left_f1 = read_px(&app, px_left);
    assert!(
        right_f1[0] > 180 && u16::from(right_f1[0]) > u16::from(right_f1[2]) * 3,
        "frame 1 phase 2 must draw disoccluded red object on the same frame, got {right_f1:?}"
    );
    assert!(
        left_f1[2] > 150 && u16::from(left_f1[2]) > u16::from(left_f1[0]) * 2,
        "frame 1 phase 2 must preserve phase-1 left blocker via LoadOp::Load, got {left_f1:?}"
    );

    // Frame 2: disoccluded_r now survives phase 1 directly while occluded_l remains culled.
    app.run_frame(FrameExecution::UpdateAndRender);
    app.world.resource::<FrameTarget>().render_result().unwrap();
    let guard = probe_slot.lock().unwrap();
    let gpu_p1_f2 = sum_indirect_instances(gpu, guard.phase1_args.as_ref().unwrap(), guard.phase1_args_len);
    let gpu_rej_f2 = read_u32_first(gpu, guard.phase1_rejected.as_ref().unwrap());
    let gpu_p2_f2 = sum_indirect_instances(gpu, guard.phase2_args.as_ref().unwrap(), guard.phase2_args_len);
    assert_eq!(
        gpu_p1_f2, 3,
        "frame 2 phase 1 must draw blocker_l, blocker_r, and disoccluded_r"
    );
    assert_eq!(gpu_rej_f2, 1, "frame 2 phase 1 must reject only occluded_l");
    assert_eq!(gpu_p2_f2, 0, "frame 2 phase 2 must keep occluded_l culled");
}

use std::sync::{Arc, Mutex, OnceLock};

use acacia_core::ShaderBackend;
use acacia_ecs::{World, WorldTransform3D};
use acacia_gpu::api::TexelCopyTextureInfo;
use acacia_gpu::{GpuDevice, GpuTextureId};
use acacia_render::camera::{CameraClearMode, CurrentRenderCameraOutput};
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot};
use acacia_render::{
    AcaciaRenderer, CameraSourceKind, EnvironmentEffects, FrameTargetKind, ViewHistoryStore, ViewKey, ViewShape,
    ViewTarget, engine::RhiRenderGraph,
};
use acacia_render3d::{Camera3D, CameraLens, ProjectionType, current_render_view_from_camera_3d};
use acacia_rhi::{
    BufferDataLayout, Extent3d, Origin3d, TextureAspect, TextureDescriptor, TextureDimension, TextureFormat,
    TextureUsages,
};
use acacia_shader::{ShaderLibrary, ShaderVariantCache};
use glam::{Quat, Vec2, Vec3};

use crate::ssr::history::AcaciaSsrSceneHistoryFeature;
use crate::ssr_temporal::{RESOLVE_ENCODED, SsrAttempt, SsrProducer, SsrTemporalState, prepare_ssr_output};
use crate::{AcaciaSsrFeature, SsrConfig};

use super::{
    GpuGraphContext, add_f32_buffer_readback_pass, add_texture_readback_pass, create_readback_buffer,
    post_shader_library, read_f32_buffer, read_vec4_buffer,
};

const WIDTH: u32 = 16;
const HEIGHT: u32 = 16;

fn ssr_camera() -> (Camera3D, WorldTransform3D) {
    let camera = Camera3D::default()
        .with_projection_type(ProjectionType::Perspective { aspect: 1.0 })
        .with_lens(CameraLens {
            field_of_view: std::f32::consts::FRAC_PI_2,
            near_clip: 1.0,
            far_clip: 6.0,
            ..CameraLens::default()
        });
    let pose = acacia_ecs::Transform3D::identity()
        .with_local_position(Vec3::new(0.0, 0.0, 2.6))
        .with_local_rotation(Quat::IDENTITY)
        .to_world();
    (camera, pose)
}

fn ssr_view_key(camera: acacia_core::Entity) -> ViewKey {
    ViewKey {
        camera: Some(camera),
        kind: Some(CameraSourceKind::Camera3D),
        target: ViewTarget::Frame(FrameTargetKind::GameView),
    }
}

fn ssr_camera_output(pre_exposure: f32) -> CurrentRenderCameraOutput {
    CurrentRenderCameraOutput {
        clear_mode: CameraClearMode::SolidColor,
        clears_color: true,
        clears_depth: true,
        draws_sky: false,
        environment_effects: EnvironmentEffects::from_bits(0).expect("empty effects"),
        pre_exposure,
        capture: false,
        motion_vectors: false,
        jitters: false,
    }
}

fn pack_gbuffer_normal(normal: Vec3) -> [u16; 4] {
    let n = normal.normalize();
    let denom = n.x.abs() + n.y.abs() + n.z.abs();
    let mut oct = Vec2::new(n.x / denom, n.y / denom);
    if n.z < 0.0 {
        let sx = if oct.x >= 0.0 { 1.0 } else { -1.0 };
        let sy = if oct.y >= 0.0 { 1.0 } else { -1.0 };
        oct = Vec2::new((1.0 - oct.y.abs()) * sx, (1.0 - oct.x.abs()) * sy);
    }
    let px = (oct.x.clamp(-1.0, 1.0) * 32767.0 + 32768.0).round() as u16;
    let py = (oct.y.clamp(-1.0, 1.0) * 32767.0 + 32768.0).round() as u16;
    [px, py, 0, 0]
}

fn upload_texture_2d(
    gpu: &GpuDevice,
    texture: &acacia_gpu::api::Texture,
    width: u32,
    height: u32,
    bytes_per_pixel: u32,
    bytes: &[u8],
) {
    gpu.write_texture(
        TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        bytes,
        BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(width * bytes_per_pixel),
            rows_per_image: Some(height),
        },
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    )
    .expect("upload SSR input texture");
}

struct SeedSsrInputsFeature;

impl AcaciaRenderFeature for SeedSsrInputsFeature {
    fn id(&self) -> &'static str {
        "test::seed_ssr_inputs"
    }

    fn name(&self) -> &str {
        "Seed SSR Inputs"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let depth_attempt = SsrTemporalState::producer_attempt(world, graph, SsrProducer::DepthCopy);
            let gbuffer_attempt = SsrTemporalState::producer_attempt(world, graph, SsrProducer::GBuffer);
            let light_attempt = SsrTemporalState::producer_attempt(world, graph, SsrProducer::DeferredLighting);
            graph.add_compute_pass("seed_ssr_producers", move |b| {
                b.set_side_effect();
                b.write_color("depth_linear", TextureFormat::R32Float);
                b.set_compute_execute(move |_ctx, _res| {
                    if let Some(attempt) = &depth_attempt {
                        attempt.producer_encoded(SsrProducer::DepthCopy);
                    }
                    if let Some(attempt) = &gbuffer_attempt {
                        attempt.producer_encoded(SsrProducer::GBuffer);
                    }
                    if let Some(attempt) = &light_attempt {
                        attempt.producer_encoded(SsrProducer::DeferredLighting);
                    }
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for SeedSsrInputsFeature {
    fn produces(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("depth_linear".into()),
            PipelineSlot::Color("normal".into()),
            PipelineSlot::Color("metallic_roughness".into()),
            PipelineSlot::Color("hdr".into()),
        ]
    }
}

struct SsrInputTextures {
    depth_linear: GpuTextureId,
    normal: GpuTextureId,
    metallic_roughness: GpuTextureId,
    hdr: GpuTextureId,
}

fn create_reflection_scene_inputs(gpu: &GpuDevice, ctx: &mut GpuGraphContext) -> SsrInputTextures {
    let usage = TextureUsages::TEXTURE_BINDING | TextureUsages::STORAGE_BINDING | TextureUsages::COPY_DST;
    let extent = Extent3d {
        width: WIDTH,
        height: HEIGHT,
        depth_or_array_layers: 1,
    };
    let depth_linear = ctx.textures.create(
        gpu,
        &TextureDescriptor::new(extent, TextureDimension::D2, TextureFormat::R32Float, usage)
            .with_label("post.gpu_test.ssr_depth"),
    );
    let normal = ctx.textures.create(
        gpu,
        &TextureDescriptor::new(extent, TextureDimension::D2, TextureFormat::Rgba16Uint, usage)
            .with_label("post.gpu_test.ssr_normal"),
    );
    let metallic_roughness = ctx.textures.create(
        gpu,
        &TextureDescriptor::new(extent, TextureDimension::D2, TextureFormat::Rg16Uint, usage)
            .with_label("post.gpu_test.ssr_mr"),
    );
    let hdr = ctx.textures.create(
        gpu,
        &TextureDescriptor::new(extent, TextureDimension::D2, TextureFormat::Rgba16Float, usage)
            .with_label("post.gpu_test.ssr_hdr"),
    );

    let mirror_normal = pack_gbuffer_normal(Vec3::new(0.85, 0.0, 0.527));
    let wall_normal = pack_gbuffer_normal(Vec3::Z);
    // IEEE 754 binary16 constants: 1.0, 0.5, 0.25, 1.0.
    let wall_hdr: [u16; 4] = [0x3C00, 0x3800, 0x3400, 0x3C00];
    let mirror_hdr: [u16; 4] = [0, 0, 0, 0x3C00];
    let mirror_mr: [u16; 2] = [0, 0x3C00];
    let wall_mr: [u16; 2] = [255u16 << 8, 0x3C00];

    let mut depth_bytes = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);
    let mut normal_bytes = Vec::with_capacity((WIDTH * HEIGHT * 8) as usize);
    let mut mr_bytes = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);
    let mut hdr_bytes = Vec::with_capacity((WIDTH * HEIGHT * 8) as usize);

    for _y in 0..HEIGHT {
        for x in 0..WIDTH {
            let is_mirror = x < WIDTH / 2;
            let depth = if is_mirror { 0.56f32 } else { 0.6f32 };
            depth_bytes.extend_from_slice(&depth.to_le_bytes());

            let n = if is_mirror { mirror_normal } else { wall_normal };
            for lane in n {
                normal_bytes.extend_from_slice(&lane.to_le_bytes());
            }

            let mr = if is_mirror { mirror_mr } else { wall_mr };
            for lane in mr {
                mr_bytes.extend_from_slice(&lane.to_le_bytes());
            }

            let h = if is_mirror { mirror_hdr } else { wall_hdr };
            for lane in h {
                hdr_bytes.extend_from_slice(&lane.to_le_bytes());
            }
        }
    }

    upload_texture_2d(
        gpu,
        ctx.textures.texture(depth_linear).expect("depth texture"),
        WIDTH,
        HEIGHT,
        4,
        &depth_bytes,
    );
    upload_texture_2d(
        gpu,
        ctx.textures.texture(normal).expect("normal texture"),
        WIDTH,
        HEIGHT,
        8,
        &normal_bytes,
    );
    upload_texture_2d(
        gpu,
        ctx.textures.texture(metallic_roughness).expect("mr texture"),
        WIDTH,
        HEIGHT,
        4,
        &mr_bytes,
    );
    upload_texture_2d(
        gpu,
        ctx.textures.texture(hdr).expect("hdr texture"),
        WIDTH,
        HEIGHT,
        8,
        &hdr_bytes,
    );

    SsrInputTextures {
        depth_linear,
        normal,
        metallic_roughness,
        hdr,
    }
}

fn ssr_test_config() -> SsrConfig {
    SsrConfig {
        max_steps: 32,
        thickness: 0.5,
        max_distance: 8.0,
        enabled: true,
        history_weight: 0.0,
    }
}

fn ssr_world_with_camera(shaders: Arc<ShaderLibrary>) -> (World, acacia_core::Entity) {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    let (camera, pose) = ssr_camera();
    let entity = world.spawn();
    let view = current_render_view_from_camera_3d(entity, &camera, &pose);
    world.add_component(entity, camera);
    world.add_component(entity, pose);
    world.insert_resource(view);
    world.insert_resource(ShaderVariantCache::new(shaders));
    (world, entity)
}

fn shaders_without_ssr_trace() -> Arc<ShaderLibrary> {
    static LIBRARY: OnceLock<Arc<ShaderLibrary>> = OnceLock::new();
    Arc::clone(LIBRARY.get_or_init(|| {
        let backend = ShaderBackend::native_for_target_os(std::env::consts::OS);
        let subset: &'static [_] = Box::leak(
            crate::shader_registry::VARIANT_SETS
                .iter()
                .filter(|set| {
                    matches!(
                        set.name,
                        "hiz_build" | "ssr_temporal" | "ssr_history_copy" | "ssao_history_copy"
                    )
                })
                .cloned()
                .collect::<Vec<_>>()
                .into_boxed_slice(),
        );
        Arc::new(
            acacia_shader_aot::build_shader_library(&[("acacia-post", subset)], &[backend])
                .expect("build SSR shader library without trace kernels"),
        )
    }))
}

struct SsrFrameOutput {
    pixels: Vec<[f32; 4]>,
    attempt: Arc<SsrAttempt>,
    result_handle: GpuTextureId,
}

fn run_ssr_frame(
    gpu: &GpuDevice,
    ctx: &mut GpuGraphContext,
    store: &mut ViewHistoryStore,
    world: &mut World,
    key: ViewKey,
    inputs: &SsrInputTextures,
    pre_exposure: f32,
) -> SsrFrameOutput {
    let shape = ViewShape {
        render_size: (WIDTH, HEIGHT),
        output_size: (WIDTH, HEIGHT),
        renderer: None,
    };
    let history = store.begin(key, shape, None, &mut ctx.pool);
    world.insert_resource(history);
    world.insert_resource(ssr_camera_output(pre_exposure));
    prepare_ssr_output(world);

    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(SeedSsrInputsFeature));
    pipeline.add_feature(Box::new(AcaciaSsrFeature::with_config(ssr_test_config())));
    pipeline.add_feature(Box::new(AcaciaSsrSceneHistoryFeature));

    let mut graph = RhiRenderGraph::new(WIDTH, HEIGHT);
    graph.import_texture("depth_linear", inputs.depth_linear);
    graph.import_texture("normal", inputs.normal);
    graph.import_texture("metallic_roughness", inputs.metallic_roughness);
    graph.import_texture("hdr", inputs.hdr);
    pipeline.build_graph(&mut graph, world);

    let attempt = SsrTemporalState::attempt(world, &graph).expect("SSR attempt active");
    let captured_handle = Arc::new(Mutex::new(None));
    let handle_sink = Arc::clone(&captured_handle);
    graph.add_compute_pass("capture_ssr_handle", move |b| {
        b.set_side_effect();
        let id = b.read("ssr_result");
        b.set_compute_execute(move |_ctx, res| {
            *handle_sink.lock().expect("handle lock") = res.allocations.texture_handle(id);
        });
    });

    let readback = create_readback_buffer(gpu, "post.gpu_test.ssr_readback", u64::from(WIDTH * HEIGHT) * 16);
    add_texture_readback_pass(&mut graph, "ssr_result", Arc::clone(&readback), WIDTH, HEIGHT);
    graph.set_output("test_readback_sink");

    ctx.execute(gpu, &mut graph, world);

    let kept = graph.take_kept_textures();
    store.keep(key, kept, &mut ctx.pool);
    store.end_frame(&mut ctx.pool);

    let pixels = read_vec4_buffer(gpu, &readback);
    let result_handle = captured_handle
        .lock()
        .expect("handle lock")
        .expect("ssr_result texture handle");
    SsrFrameOutput {
        pixels,
        attempt,
        result_handle,
    }
}

#[test]
fn ssr_hiz_pyramid_propagates_minimum_depth_across_every_mip() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut ctx = GpuGraphContext::new();
    let inputs = create_reflection_scene_inputs(&gpu, &mut ctx);

    // Fill depth_linear with 0.8 everywhere except (15, 15) = 0.2 so every mip
    // level's bottom-right cell must pick up 0.2 while its top-left cell stays 0.8.
    let mut depth_bytes = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let depth = if x == WIDTH - 1 && y == HEIGHT - 1 {
                0.2f32
            } else {
                0.8f32
            };
            depth_bytes.extend_from_slice(&depth.to_le_bytes());
        }
    }
    upload_texture_2d(
        &gpu,
        ctx.textures.texture(inputs.depth_linear).expect("depth texture"),
        WIDTH,
        HEIGHT,
        4,
        &depth_bytes,
    );

    let (mut world, entity) = ssr_world_with_camera(post_shader_library());
    let key = ssr_view_key(entity);
    let mut store = ViewHistoryStore::default();
    let shape = ViewShape {
        render_size: (WIDTH, HEIGHT),
        output_size: (WIDTH, HEIGHT),
        renderer: None,
    };
    let history = store.begin(key, shape, None, &mut ctx.pool);
    world.insert_resource(history);
    world.insert_resource(ssr_camera_output(1.0));
    prepare_ssr_output(&mut world);

    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(SeedSsrInputsFeature));
    pipeline.add_feature(Box::new(AcaciaSsrFeature::with_config(ssr_test_config())));

    let mut graph = RhiRenderGraph::new(WIDTH, HEIGHT);
    graph.import_texture("depth_linear", inputs.depth_linear);
    graph.import_texture("normal", inputs.normal);
    graph.import_texture("metallic_roughness", inputs.metallic_roughness);
    graph.import_texture("hdr", inputs.hdr);
    pipeline.build_graph(&mut graph, &world);

    let attempt = SsrTemporalState::attempt(&world, &graph).expect("SSR attempt active");
    let captured_handle = Arc::new(Mutex::new(None));
    let handle_sink = Arc::clone(&captured_handle);
    graph.add_compute_pass("capture_ssr_handle", move |b| {
        b.set_side_effect();
        let id = b.read("ssr_result");
        b.set_compute_execute(move |_ctx, res| {
            *handle_sink.lock().expect("handle lock") = res.allocations.texture_handle(id);
        });
    });

    // 16x16 pyramid has 4 mips: 256 + 64 + 16 + 4 = 340 f32 entries.
    let total_entries = 340u32;
    let readback = create_readback_buffer(&gpu, "post.gpu_test.hiz_readback", u64::from(total_entries) * 4);
    add_f32_buffer_readback_pass(&mut graph, "ssr_hiz_pyramid", Arc::clone(&readback), total_entries);
    graph.set_output("test_readback_sink");

    ctx.execute(&gpu, &mut graph, &world);
    let pyramid = read_f32_buffer(&gpu, &readback);
    let result_handle = captured_handle.lock().expect("handle lock").expect("ssr_result handle");
    assert!(
        attempt.result_ready(result_handle),
        "SSR attempt must mark result ready after HiZ, trace and history passes"
    );

    let assert_near = |actual: f32, expected: f32, label: &str| {
        assert!(
            (actual - expected).abs() < 1e-4,
            "{label}: expected {expected}, got {actual}"
        );
    };
    assert_near(pyramid[0], 0.8, "mip0(0,0)");
    assert_near(pyramid[15 * 16 + 15], 0.2, "mip0(15,15)");
    assert_near(pyramid[256], 0.8, "mip1(0,0)");
    assert_near(pyramid[256 + 7 * 8 + 7], 0.2, "mip1(7,7)");
    assert_near(pyramid[320], 0.8, "mip2(0,0)");
    assert_near(pyramid[320 + 3 * 4 + 3], 0.2, "mip2(3,3)");
    assert_near(pyramid[336], 0.8, "mip3(0,0)");
    assert_near(pyramid[336 + 2 + 1], 0.2, "mip3(1,1)");
}

#[test]
fn ssr_two_frame_reflection_applies_exposure_ratio_and_guards_invalid_history() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };

    // Case A: Frame 1 has no prior source (must output zero alpha) and populates history;
    // Frame 2 with pre_exposure=4.0 over Frame 1's 2.0 must reflect wall color scaled by 2.0.
    {
        let mut ctx = GpuGraphContext::new();
        let inputs = create_reflection_scene_inputs(&gpu, &mut ctx);
        let (mut world, entity) = ssr_world_with_camera(post_shader_library());
        let key = ssr_view_key(entity);
        let mut store = ViewHistoryStore::default();

        let frame1 = run_ssr_frame(&gpu, &mut ctx, &mut store, &mut world, key, &inputs, 2.0);
        assert!(
            frame1.attempt.result_ready(frame1.result_handle),
            "frame 1 must complete HiZ, trace and first-frame history snapshot"
        );
        let frame1_max_alpha = frame1.pixels.iter().map(|p| p[3]).fold(0.0f32, f32::max);
        assert_eq!(
            frame1_max_alpha, 0.0,
            "frame 1 without prior source must output zero confidence (got {frame1_max_alpha})"
        );

        let frame2 = run_ssr_frame(&gpu, &mut ctx, &mut store, &mut world, key, &inputs, 4.0);
        assert!(
            frame2.attempt.result_ready(frame2.result_handle),
            "frame 2 must complete HiZ, trace, temporal resolve and history snapshot"
        );
        let pixels = &frame2.pixels;
        let mirror_hits: Vec<[f32; 4]> = (0..HEIGHT)
            .flat_map(|y| (0..WIDTH / 2).map(move |x| pixels[(y * WIDTH + x) as usize]))
            .filter(|px| px[3] > 0.5)
            .collect();
        assert!(
            !mirror_hits.is_empty(),
            "frame 2 mirror pixels must reflect the right-half wall with confidence > 0.5"
        );
        let max_red = mirror_hits.iter().map(|p| p[0]).fold(0.0f32, f32::max);
        assert!(
            (1.5..=2.5).contains(&max_red),
            "reflected wall red (1.0) scaled by exposure_ratio (4.0 / 2.0 = 2.0) must be near 2.0 (got {max_red})"
        );
    }

    // Case B: Frame 2 with zero pre_exposure (exposure_ratio = 0.0) must disable history.
    {
        let mut ctx = GpuGraphContext::new();
        let inputs = create_reflection_scene_inputs(&gpu, &mut ctx);
        let (mut world, entity) = ssr_world_with_camera(post_shader_library());
        let key = ssr_view_key(entity);
        let mut store = ViewHistoryStore::default();

        let _frame1 = run_ssr_frame(&gpu, &mut ctx, &mut store, &mut world, key, &inputs, 2.0);
        let frame2 = run_ssr_frame(&gpu, &mut ctx, &mut store, &mut world, key, &inputs, 0.0);
        let max_alpha = frame2.pixels.iter().map(|p| p[3]).fold(0.0f32, f32::max);
        assert_eq!(
            max_alpha, 0.0,
            "zero exposure_ratio must treat SSR history as invalid (got {max_alpha})"
        );
    }

    // Case C: Frame 2 with infinite pre_exposure (non-finite positive ratio) must disable history.
    {
        let mut ctx = GpuGraphContext::new();
        let inputs = create_reflection_scene_inputs(&gpu, &mut ctx);
        let (mut world, entity) = ssr_world_with_camera(post_shader_library());
        let key = ssr_view_key(entity);
        let mut store = ViewHistoryStore::default();

        let _frame1 = run_ssr_frame(&gpu, &mut ctx, &mut store, &mut world, key, &inputs, 2.0);
        let frame2 = run_ssr_frame(&gpu, &mut ctx, &mut store, &mut world, key, &inputs, f32::INFINITY);
        let max_alpha = frame2.pixels.iter().map(|p| p[3]).fold(0.0f32, f32::max);
        assert_eq!(
            max_alpha, 0.0,
            "infinite exposure_ratio must treat SSR history as invalid (got {max_alpha})"
        );
    }

    // Case D: Frame 2 where ssr_hiz succeeds but ssr trace skips (missing trace shader)
    // must keep ssr_temporal from encoding RESOLVE_ENCODED.
    {
        let mut ctx = GpuGraphContext::new();
        let inputs = create_reflection_scene_inputs(&gpu, &mut ctx);
        let (mut world, entity) = ssr_world_with_camera(post_shader_library());
        let key = ssr_view_key(entity);
        let mut store = ViewHistoryStore::default();

        let _frame1 = run_ssr_frame(&gpu, &mut ctx, &mut store, &mut world, key, &inputs, 2.0);
        world.insert_resource(ShaderVariantCache::new(shaders_without_ssr_trace()));
        let frame2 = run_ssr_frame(&gpu, &mut ctx, &mut store, &mut world, key, &inputs, 2.0);
        assert!(
            !frame2.attempt.stages_ready(RESOLVE_ENCODED),
            "ssr_temporal must not encode RESOLVE_ENCODED when ssr trace did not run"
        );
    }
}

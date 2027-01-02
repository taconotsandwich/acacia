use acacia_core::engine::EntityBits;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use acacia_core::Entity;
use acacia_ecs::{Resource, World};
use acacia_ffi_abi::{Out, out_value};
use acacia_gpu::readback::ReadbackRegistry;
use acacia_gpu::runtime_texture::RuntimeTextureRegistry;
use acacia_gpu::{
    BindGroupStore, BufferPool, BufferStore, GpuDevice, PipelineCache, SamplerCache, TextureFormat as GpuTextureFormat,
    TexturePool, TextureStore,
};
use acacia_image::{ATEX_MAGIC, ATEX_VERSION, ImageFormat};
use acacia_render::config::assemble_default_renderers;
use acacia_render::{
    AcaciaRenderPipelineFrame, AcaciaRenderer, CameraRenderers, CameraSourceKind, CullingParams, CurrentRenderCamera,
    FrameTargetDescriptor, FrameTargetKind, KindCameras, RenderFrame, RenderOutputDescriptor, RenderOutputPreparers,
    RenderPipelineCallback, RenderPipelineEventKind, RenderPipelineOverrideError, ScreenCaptureRequests,
    engine::RhiRenderGraph, install_render_pipeline_host, render_pipeline_system,
};
use acacia_rendering_ffi::render_pipeline::{
    acacia_raster_pass_begin, acacia_raster_pass_clear, acacia_raster_pass_end, acacia_raster_pass_write_color,
    acacia_render_graph_frame_output, acacia_render_pipeline_event_get_camera,
    acacia_render_pipeline_events_set_callback, acacia_render_pipeline_frame_abort_graph,
    acacia_render_pipeline_frame_begin_graph, acacia_render_pipeline_frame_cull,
    acacia_render_pipeline_frame_execute_graph, acacia_render_pipeline_frame_render_camera,
    acacia_render_pipeline_frame_render_cameras, enter_render_pipeline_frame,
};
use acacia_rendering_ffi::screen_capture::{
    acacia_screen_capture_get_data, acacia_screen_capture_poll, acacia_screen_capture_release,
    acacia_screen_capture_request, acacia_screen_capture_size,
};
use acacia_rendering_ffi::texture::{acacia_runtime_texture_create_from_image, acacia_runtime_texture_destroy};
use acacia_rhi::Handle;
use acacia_rhi::TextureFormat;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

static WORLD_PTR_LOCK: Mutex<()> = Mutex::new(());

/// What a poll writes for a request that waits and for one that is finished.
const PENDING: u8 = 0;
const DONE: u8 = 1;

/// A 4x2 image whose top row is red and bottom row blue.
const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

fn rows() -> Vec<u8> {
    [RED.repeat(4), BLUE.repeat(4)].concat()
}

/// An ATEX texture of `format`, `width` x `height`, with one level holding
/// `data`.
fn atex(format: ImageFormat, width: u32, height: u32, data: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(ATEX_MAGIC);
    bytes.extend_from_slice(&ATEX_VERSION.to_le_bytes());
    bytes.extend_from_slice(&width.to_le_bytes());
    bytes.extend_from_slice(&height.to_le_bytes());
    bytes.extend_from_slice(&format.stable_id().to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
    bytes.extend_from_slice(data);
    bytes
}

#[test]
fn rendered_frame_reads_back_through_screen_capture_calls() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (width, height) = (3, 2);
    let mut world = World::new();
    world.insert_resource(ScreenCaptureRequests::default());
    world.insert_resource(ReadbackRegistry::new());
    let mut textures = TextureStore::new();
    let target = FrameTargetDescriptor::new(
        FrameTargetKind::Test,
        "capture",
        width,
        height,
        TextureFormat::Rgba8Unorm,
    )
    .with_debug_readback()
    .create(&gpu, &mut textures);
    world.insert_resource(target);
    world.insert_resource(textures);
    world.insert_resource(BufferStore::new());
    world.insert_resource(BufferPool::new());
    world.insert_resource(TexturePool::new());
    world.insert_resource(RhiRenderGraph::new(width, height));
    world.insert_resource(AcaciaRenderer::new());
    world.insert_resource(acacia_render::config::RenderFeatureConstructorRegistry::new());
    let empty_config = acacia_binary::binary_value::encode(&acacia_binary::Value::Table(acacia_binary::Table::new()))
        .expect("empty config encodes");
    acacia_render::config::apply_authored_config(&mut world, &empty_config).expect("empty renderer assembles");
    world.insert_resource(gpu);

    {
        let _lock = WORLD_PTR_LOCK.lock().unwrap();
        enter_world(&mut world, |scope| {
            let (status, handle) = out_value(|out| acacia_screen_capture_request(out));
            assert_eq!(status, StatusCode::Ok);
            assert_ne!(handle, 0);

            // The default output clears the frame to opaque black.
            scope.with_mut(render_pipeline_system);
            let (mut captured_width, mut captured_height) = (0, 0);
            assert_eq!(
                acacia_screen_capture_size(handle, Out::from(&mut captured_width), Out::from(&mut captured_height),),
                StatusCode::Ok
            );
            assert_eq!((captured_width, captured_height), (width, height));

            let deadline = Instant::now() + Duration::from_secs(20);
            let status = loop {
                let mut polled = 0_u8;
                assert_eq!(
                    acacia_screen_capture_poll(handle, Out::from(&mut polled), Out::from(&mut 0)),
                    StatusCode::Ok
                );
                if polled != PENDING || Instant::now() >= deadline {
                    break polled;
                }
                std::thread::sleep(Duration::from_millis(1));
            };
            assert_eq!(status, DONE);

            let mut pixels = vec![0xAA_u8; (width * height * 4) as usize];
            // SAFETY: `pixels` is `pixels.len()` writable bytes.
            let status = unsafe { acacia_screen_capture_get_data(handle, pixels.as_mut_ptr(), pixels.len() as i32) };
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(pixels, [0, 0, 0, 255].repeat((width * height) as usize));
            assert_eq!(acacia_screen_capture_release(handle), StatusCode::Ok);
        })
        .expect("no world is bound");
    }

    if let Some(gpu) = world.remove_resource::<GpuDevice>() {
        gpu.poll_and_destroy().expect("screen capture GPU resources retire");
    }
}

#[test]
fn image_texture_uploads_at_once_and_refuses_an_oversized_image() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let max = gpu.limits().max_texture_dimension_2d;
    let mut world = World::new();
    world.insert_resource(RuntimeTextureRegistry::new());
    world.insert_resource(TextureStore::new());
    world.insert_resource(gpu);

    {
        let _lock = WORLD_PTR_LOCK.lock().unwrap();
        enter_world(&mut world, |scope| {
            let bytes = atex(ImageFormat::Rgba8, 4, 2, &rows());
            let (status, handle) = out_value(|out| {
                // SAFETY: `bytes` is `bytes.len()` readable bytes.
                unsafe { acacia_runtime_texture_create_from_image(bytes.as_ptr(), bytes.len() as i32, 1, out) }
            });
            assert_eq!(status, StatusCode::Ok);
            scope.with_mut(|world| {
                let registry = world.resource::<RuntimeTextureRegistry>();
                let texture = registry
                    .get(Handle::from_bits(handle).unwrap())
                    .expect("the handle names the new texture");
                assert_eq!(texture.format, GpuTextureFormat::Rgba8UnormSrgb);
                let state = acacia_gpu::engine::RuntimeTextureState::of(texture);
                assert_eq!(state.cpu_buffer, rows());
                assert!(state.gpu_texture.is_some(), "the texture is drawable at once");
                assert!(!state.gpu_dirty);
            });

            let wide = atex(ImageFormat::Rgba8, max + 1, 1, &vec![0; (max as usize + 1) * 4]);
            let (status, _) = out_value(|out| {
                // SAFETY: `wide` is `wide.len()` readable bytes.
                unsafe { acacia_runtime_texture_create_from_image(wide.as_ptr(), wide.len() as i32, 1, out) }
            });
            assert_eq!(status, StatusCode::InvalidArgument);
            let message = peek_last_error();
            assert!(message.contains(&format!("{}x1", max + 1)), "{message}");
            assert!(message.contains(&format!("at most {max}")), "{message}");

            assert_eq!(acacia_runtime_texture_destroy(handle), StatusCode::Ok);
        })
        .expect("no world is bound");
    }

    if let Some(gpu) = world.remove_resource::<GpuDevice>() {
        gpu.poll_and_destroy().expect("texture GPU resources retire");
    }
}

#[derive(Default)]
struct RenderedCameras(Vec<Option<u32>>);

impl Resource for RenderedCameras {}

fn record_prepared_camera(world: &mut World) {
    let entity = world
        .get_resource::<CurrentRenderCamera>()
        .and_then(|camera| camera.entity)
        .map(Entity::index);
    world.resource_mut::<RenderedCameras>().0.push(entity);
}

fn three_cameras(_: &World) -> Vec<(i32, RenderOutputDescriptor)> {
    vec![
        (
            0,
            RenderOutputDescriptor::new(Some(Entity::new(10, 1)), None).with_kind(Some(CameraSourceKind::Camera3D)),
        ),
        (
            1,
            RenderOutputDescriptor::new(Some(Entity::new(20, 1)), None).with_kind(Some(CameraSourceKind::Camera3D)),
        ),
        (
            2,
            RenderOutputDescriptor::new(Some(Entity::new(30, 1)), None)
                .with_kind(Some(CameraSourceKind::Camera3D))
                .with_is_main_camera(true),
        ),
    ]
}

fn render_camera_stub(world: &mut World, frame: &mut RenderFrame<'_>, output: RenderOutputDescriptor) {
    frame.render_output(world, output);
}

fn pack_entity(entity: Entity) -> u64 {
    u64::from(entity.index()) | (u64::from(entity.generation()) << 32)
}

fn setup_frame_world(gpu: GpuDevice, kind: FrameTargetKind) -> (World, acacia_render::FrameTarget) {
    let mut textures = TextureStore::new();
    let target = FrameTargetDescriptor::new(kind, "ffi_frame_test", 16, 16, TextureFormat::Rgba8UnormSrgb)
        .create(&gpu, &mut textures);
    let mut world = World::new();
    world.insert_resource(gpu);
    world.insert_resource(textures);
    world.insert_resource(BufferStore::new());
    world.insert_resource(BufferPool::new());
    world.insert_resource(TexturePool::new());
    world.insert_resource(PipelineCache::new());
    world.insert_resource(BindGroupStore::new());
    world.insert_resource(SamplerCache::new());
    world.insert_resource(RhiRenderGraph::new(16, 16));
    world.insert_resource(AcaciaRenderer::new());
    world.insert_resource(RenderedCameras::default());

    let mut preparers = RenderOutputPreparers::default();
    preparers.register(&[], record_prepared_camera);
    world.insert_resource(preparers);

    let mut renderers = CameraRenderers::default();
    renderers.register_kind_cameras(
        CameraSourceKind::Camera3D,
        KindCameras::new(three_cameras, render_camera_stub),
    );
    world.insert_resource(renderers);
    assemble_default_renderers(&mut world).expect("default renderers assemble");
    world.insert_resource(target.clone());
    (world, target)
}

#[test]
fn frame_c_abi_drives_cameras_passes_and_unwind_recovery() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut world, target) = setup_frame_world(gpu, FrameTargetKind::EditorViewport);

    struct RenderAllHost(Arc<Mutex<Option<StatusCode>>>);
    impl RenderPipelineCallback for RenderAllHost {
        fn render_frame(&self, frame: &mut AcaciaRenderPipelineFrame<'_>) -> Result<(), RenderPipelineOverrideError> {
            let status = enter_render_pipeline_frame(frame, || acacia_render_pipeline_frame_render_cameras());
            *self.0.lock().unwrap() = Some(status);
            Ok(())
        }
    }

    let status = Arc::new(Mutex::new(None));
    install_render_pipeline_host(&mut world, Arc::new(RenderAllHost(Arc::clone(&status))));
    render_pipeline_system(&mut world);
    assert_eq!(target.render_failure(), None);
    assert_eq!(*status.lock().unwrap(), Some(StatusCode::Ok));
    assert_eq!(world.resource::<RenderedCameras>().0, [Some(10), Some(20), Some(30)]);

    struct CustomOrderHost(Arc<Mutex<Vec<StatusCode>>>);
    impl RenderPipelineCallback for CustomOrderHost {
        fn render_frame(&self, frame: &mut AcaciaRenderPipelineFrame<'_>) -> Result<(), RenderPipelineOverrideError> {
            let out = enter_render_pipeline_frame(frame, || {
                vec![
                    acacia_render_pipeline_frame_render_camera(99, 0, 0, 0),
                    acacia_render_pipeline_frame_render_camera(2, 0, 0, 0),
                    acacia_render_pipeline_frame_render_camera(-1, pack_entity(Entity::new(10, 1)), 1, 0),
                    acacia_render_pipeline_frame_render_camera(-1, pack_entity(Entity::new(999, 1)), 1, 0),
                ]
            });
            *self.0.lock().unwrap() = out;
            Ok(())
        }
    }

    world.resource_mut::<RenderedCameras>().0.clear();
    let statuses = Arc::new(Mutex::new(Vec::new()));
    install_render_pipeline_host(&mut world, Arc::new(CustomOrderHost(Arc::clone(&statuses))));
    render_pipeline_system(&mut world);
    assert_eq!(target.render_failure(), None);
    assert_eq!(
        *statuses.lock().unwrap(),
        vec![
            StatusCode::ReferenceNotFound,
            StatusCode::Ok,
            StatusCode::Ok,
            StatusCode::ReferenceNotFound,
        ]
    );
    assert_eq!(world.resource::<RenderedCameras>().0, [Some(30), Some(10)]);
    assert_eq!(acacia_render_pipeline_frame_render_cameras(), StatusCode::NotReady);

    struct PanickingScopedHost;
    impl RenderPipelineCallback for PanickingScopedHost {
        fn render_frame(&self, frame: &mut AcaciaRenderPipelineFrame<'_>) -> Result<(), RenderPipelineOverrideError> {
            enter_render_pipeline_frame(frame, || {
                panic!("unwind inside active frame scope");
            });
            Ok(())
        }
    }

    world.resource_mut::<RenderedCameras>().0.clear();
    install_render_pipeline_host(&mut world, Arc::new(PanickingScopedHost));
    render_pipeline_system(&mut world);
    assert_eq!(target.render_failure(), None);
    assert_eq!(acacia_render_pipeline_frame_render_cameras(), StatusCode::NotReady);
    assert_eq!(world.resource::<RenderedCameras>().0, [Some(10), Some(20), Some(30)]);

    struct ExecuteGraphHost(Arc<Mutex<Option<StatusCode>>>);
    impl RenderPipelineCallback for ExecuteGraphHost {
        fn render_frame(&self, frame: &mut AcaciaRenderPipelineFrame<'_>) -> Result<(), RenderPipelineOverrideError> {
            let status = enter_render_pipeline_frame(frame, || {
                assert_eq!(acacia_render_pipeline_frame_begin_graph(), StatusCode::Ok);
                let (st, out) = out_value(|ptr| acacia_render_graph_frame_output(ptr));
                assert_eq!(st, StatusCode::Ok);
                assert_ne!(out, 0);
                // SAFETY: static byte string.
                let begin_pass = unsafe { acacia_raster_pass_begin(b"ffi_clear".as_ptr(), 9) };
                assert_eq!(begin_pass, StatusCode::Ok);
                assert_eq!(acacia_raster_pass_write_color(out), StatusCode::Ok);
                assert_eq!(
                    acacia_raster_pass_clear(1, 0.25, 0.5, 0.75, 1.0, 0, 1.0),
                    StatusCode::Ok
                );
                assert_eq!(acacia_raster_pass_end(), StatusCode::Ok);
                acacia_render_pipeline_frame_execute_graph()
            });
            *self.0.lock().unwrap() = Some(status);
            Ok(())
        }
    }

    let graph_status = Arc::new(Mutex::new(None));
    install_render_pipeline_host(&mut world, Arc::new(ExecuteGraphHost(Arc::clone(&graph_status))));
    render_pipeline_system(&mut world);
    assert_eq!(target.render_failure(), None);
    assert_eq!(*graph_status.lock().unwrap(), Some(StatusCode::Ok));
    acacia_render_pipeline_frame_abort_graph();

    if let Some(gpu) = world.remove_resource::<GpuDevice>() {
        gpu.poll_and_destroy().expect("frame FFI GPU resources retire");
    }
}

#[test]
fn frame_cull_and_pipeline_events_c_abi_round_trip() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut world, target) = setup_frame_world(gpu, FrameTargetKind::Test);

    fn mock_culler(_: &World, params: &CullingParams) -> Vec<Entity> {
        if params.culling_mask().value() & 0b01 != 0 {
            vec![Entity::new(501, 2), Entity::new(502, 1)]
        } else {
            Vec::new()
        }
    }
    world
        .resource_mut::<CameraRenderers>()
        .register_kind_culler(CameraSourceKind::Camera3D, mock_culler);

    static RECORDED_EVENTS: Mutex<Vec<(u8, u8, Option<u32>)>> = Mutex::new(Vec::new());
    unsafe extern "C" fn record_event(kind: u8, has_camera: u8) {
        let cam_entity = if has_camera != 0 {
            let mut entity = 0_u64;
            let mut cam_kind = 0_i32;
            let mut w = 0_u32;
            let mut h = 0_u32;
            let mut mask = 0_u32;
            let mut clear = 0_u8;
            let mut flags = 0_u8;
            let mut vp = [0.0_f32; 4];
            let mut renderer = [0_u8; 16];
            let status = acacia_render_pipeline_event_get_camera(
                Out::from(&mut entity),
                Out::from(&mut cam_kind),
                Out::from(&mut w),
                Out::from(&mut h),
                Out::from(&mut mask),
                Out::from(&mut clear),
                Out::from(&mut flags),
                Out::from(&mut vp),
                Out::from(&mut renderer),
            );
            assert_eq!(status, StatusCode::Ok);
            Some(entity as u32)
        } else {
            None
        };
        RECORDED_EVENTS.lock().unwrap().push((kind, has_camera, cam_entity));
    }

    struct CullHost(Arc<Mutex<Vec<u64>>>);
    impl RenderPipelineCallback for CullHost {
        fn render_frame(&self, frame: &mut AcaciaRenderPipelineFrame<'_>) -> Result<(), RenderPipelineOverrideError> {
            enter_render_pipeline_frame(frame, || {
                let id = glam::Mat4::IDENTITY.to_cols_array();
                let mut count = 0_i32;
                let mut first_buf = [0_u64; 1];
                // SAFETY: `id` has 16 floats and `first_buf` has 1 writable u64.
                let st1 = unsafe {
                    acacia_render_pipeline_frame_cull(
                        id.as_ptr(),
                        id.as_ptr(),
                        0b01,
                        1,
                        0,
                        0,
                        first_buf.as_mut_ptr(),
                        1,
                        Out::from(&mut count),
                    )
                };
                assert_eq!(st1, StatusCode::Ok);
                assert_eq!(count, 2);

                let mut full_buf = vec![0_u64; count as usize];
                let mut count2 = 0_i32;
                // SAFETY: `id` has 16 floats and `full_buf` has `count` writable u64s.
                let st2 = unsafe {
                    acacia_render_pipeline_frame_cull(
                        id.as_ptr(),
                        id.as_ptr(),
                        0b01,
                        1,
                        0,
                        0,
                        full_buf.as_mut_ptr(),
                        count,
                        Out::from(&mut count2),
                    )
                };
                assert_eq!(st2, StatusCode::Ok);
                assert_eq!(count2, 2);
                *self.0.lock().unwrap() = full_buf;
                assert_eq!(acacia_render_pipeline_frame_render_cameras(), StatusCode::Ok);
            });
            Ok(())
        }
    }

    let culled = Arc::new(Mutex::new(Vec::new()));
    install_render_pipeline_host(&mut world, Arc::new(CullHost(Arc::clone(&culled))));
    RECORDED_EVENTS.lock().unwrap().clear();

    {
        let _lock = WORLD_PTR_LOCK.lock().unwrap();
        enter_world(&mut world, |scope| {
            // SAFETY: `record_event` is a valid non-unwinding `extern "C"` fn pointer.
            let set_status = unsafe { acacia_render_pipeline_events_set_callback(Some(record_event)) };
            assert_eq!(set_status, StatusCode::Ok);
            scope.with_mut(render_pipeline_system);
            // SAFETY: null clears the callback.
            let clear_status = unsafe { acacia_render_pipeline_events_set_callback(None) };
            assert_eq!(clear_status, StatusCode::Ok);
        })
        .expect("no world is bound");
    }

    assert_eq!(target.render_failure(), None);
    assert_eq!(
        *culled.lock().unwrap(),
        vec![pack_entity(Entity::new(501, 2)), pack_entity(Entity::new(502, 1)),]
    );
    assert_eq!(
        *RECORDED_EVENTS.lock().unwrap(),
        vec![
            (RenderPipelineEventKind::BeginFrameRendering as u8, 0, None),
            (RenderPipelineEventKind::BeginCameraRendering as u8, 1, Some(10)),
            (RenderPipelineEventKind::EndCameraRendering as u8, 1, Some(10)),
            (RenderPipelineEventKind::BeginCameraRendering as u8, 1, Some(20)),
            (RenderPipelineEventKind::EndCameraRendering as u8, 1, Some(20)),
            (RenderPipelineEventKind::BeginCameraRendering as u8, 1, Some(30)),
            (RenderPipelineEventKind::EndCameraRendering as u8, 1, Some(30)),
            (RenderPipelineEventKind::EndFrameRendering as u8, 0, None),
        ]
    );

    if let Some(gpu) = world.remove_resource::<GpuDevice>() {
        gpu.poll_and_destroy().expect("frame FFI GPU resources retire");
    }
}

#[test]
fn graphics_blit_draws_all_four_texture_ref_kinds_converts_format_cleans_up_and_refuses_bad_inputs() {
    use acacia_binary::{Table, Value};
    use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
    use acacia_core::{AssetId, ShaderBackend};
    use acacia_gpu::runtime_render_texture::RuntimeRenderTextureRegistry;
    use acacia_image::Texture;
    use acacia_loader::AssetServer;
    use acacia_render::render_texture_asset::{RenderTexture, RenderTextureAssetLoader};
    use acacia_rendering_ffi::texture::{
        acacia_graphics_blit, acacia_runtime_render_texture_create, acacia_runtime_texture_apply,
        acacia_runtime_texture_create, acacia_runtime_texture_destroy, acacia_runtime_texture_set_pixels,
    };
    use acacia_rhi::{Extent3d, TextureDescriptor, TextureDimension, TextureUsages};
    use acacia_scripting_core::types::FfiTextureRef;
    use acacia_shader::ShaderVariantCache;

    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let backend = match gpu.backend().id {
        acacia_rhi::BackendId::METAL => ShaderBackend::Metal,
        acacia_rhi::BackendId::WGPU => ShaderBackend::Wgpu,
        acacia_rhi::BackendId::VULKAN => ShaderBackend::Ash,
        other => panic!("unsupported GPU backend: {other:?}"),
    };
    let shaders = Arc::new(
        acacia_shader_aot::build_shader_library(
            &[("acacia-render", acacia_render::shader_registry::VARIANT_SETS)],
            &[backend],
        )
        .expect("build shared filter shaders"),
    );

    let mut world = World::new();
    world.insert_resource(TextureStore::new());
    world.insert_resource(RuntimeTextureRegistry::new());
    world.insert_resource(RuntimeRenderTextureRegistry::new());
    world.insert_resource(ShaderVariantCache::new(shaders));
    struct RawRgba8TextureLoader;
    impl acacia_loader::loader::AssetLoader for RawRgba8TextureLoader {
        type Asset = Texture;
        fn load(
            &self,
            bytes: &[u8],
            _: &mut acacia_loader::loader::LoadContext,
        ) -> Result<Self::Asset, acacia_loader::AssetError> {
            Ok(acacia_image::engine::texture_new(
                4,
                4,
                ImageFormat::Rgba8,
                bytes.to_vec(),
                Vec::new(),
            ))
        }
        fn extensions(&self) -> &[&str] {
            &["raw"]
        }
    }

    let mut server = AssetServer::new();
    server.register_loader(RawRgba8TextureLoader);
    server.register_loader(RenderTextureAssetLoader);
    world.insert_resource(server);
    world.insert_resource(gpu);

    let read_rt = |world: &World, handle_bits: u64| -> Vec<u8> {
        let handle = Handle::from_bits(handle_bits).unwrap();
        let runtime_render_textures = world.resource::<RuntimeRenderTextureRegistry>();
        let entry = runtime_render_textures.get(handle).unwrap();
        let gpu_tex = acacia_gpu::engine::RuntimeRenderTextureState::of(entry)
            .color_texture
            .expect("destination GPU color target");
        let textures = world.resource::<TextureStore>();
        let gpu = world.resource::<GpuDevice>();
        pollster::block_on(acacia_gpu::read_texture_rgba8(
            &gpu,
            textures.texture(gpu_tex).unwrap(),
            entry.width,
            entry.height,
        ))
    };

    let solid = |rgba: [u8; 4], count: usize| -> Vec<u8> { rgba.repeat(count) };
    let assert_solid = |pixels: &[u8], expected: [u8; 4], tol: u8, label: &str| {
        assert_eq!(pixels.len(), 4 * 4 * 4, "{label}: pixel buffer size");
        for (i, chunk) in pixels.as_chunks::<4>().0.iter().enumerate() {
            for c in 0..4 {
                assert!(
                    chunk[c].abs_diff(expected[c]) <= tol,
                    "{label} pixel {i} channel {c}: got {chunk:?}, expected {expected:?}"
                );
            }
        }
    };

    // Loaded Texture asset (4x4 green) and RenderTexture (4x4 sRGB).
    let asset_id = AssetId::from_stable_name("blit-test-image-asset");
    let _img_keepalive = world
        .resource::<AssetServer>()
        .load_from_bytes::<Texture>(asset_id, &solid([0, 255, 0, 255], 16));

    let rt_asset_id = AssetId::from_stable_name("blit-test-rt-asset");
    let rt_asset_bytes = acacia_binary::binary_value::encode(&Value::Table(Table::from_iter([
        ("width".into(), Value::Integer(4)),
        ("height".into(), Value::Integer(4)),
        ("format".into(), Value::Integer(0)),
    ])))
    .unwrap();
    let _rt_keepalive = world
        .resource::<AssetServer>()
        .load_from_bytes::<RenderTexture>(rt_asset_id, &rt_asset_bytes);

    {
        let _lock = WORLD_PTR_LOCK.lock().unwrap();
        enter_world(&mut world, |scope| {
            let (st, dst) = out_value(|out| {
                acacia_runtime_render_texture_create(4, 4, GpuTextureFormat::Rgba8UnormSrgb as u8, out)
            });
            assert_eq!(st, StatusCode::Ok);

            // 1. RuntimeTexture (Rgba8UnormSrgb red) -> destination RuntimeRenderTexture.
            let (st, rt_red) =
                out_value(|out| acacia_runtime_texture_create(4, 4, GpuTextureFormat::Rgba8UnormSrgb as u8, out));
            assert_eq!(st, StatusCode::Ok);
            let red_bytes = solid([255, 0, 0, 255], 16);
            // SAFETY: `red_bytes` has `red_bytes.len()` readable bytes.
            let set_red =
                unsafe { acacia_runtime_texture_set_pixels(rt_red, red_bytes.as_ptr(), red_bytes.len() as i32) };
            assert_eq!(set_red, StatusCode::Ok);
            assert_eq!(acacia_runtime_texture_apply(rt_red), StatusCode::Ok);
            let runtime_ref = FfiTextureRef::from(texture_ref_from_parts(TextureRefParts::RuntimeTexture(rt_red)));
            assert_eq!(acacia_graphics_blit(Some(&runtime_ref), dst), StatusCode::Ok);
            scope.with_mut(|w| assert_solid(&read_rt(w, dst), [255, 0, 0, 255], 2, "runtime srgb red"));

            // 2. RuntimeRenderTexture (populated by blitting blue into it) -> destination RuntimeRenderTexture.
            let (st, src_render) = out_value(|out| {
                acacia_runtime_render_texture_create(4, 4, GpuTextureFormat::Rgba8UnormSrgb as u8, out)
            });
            assert_eq!(st, StatusCode::Ok);
            let (st, rt_blue) =
                out_value(|out| acacia_runtime_texture_create(4, 4, GpuTextureFormat::Rgba8UnormSrgb as u8, out));
            assert_eq!(st, StatusCode::Ok);
            let blue_bytes = solid([0, 0, 255, 255], 16);
            // SAFETY: `blue_bytes` has `blue_bytes.len()` readable bytes.
            let set_blue =
                unsafe { acacia_runtime_texture_set_pixels(rt_blue, blue_bytes.as_ptr(), blue_bytes.len() as i32) };
            assert_eq!(set_blue, StatusCode::Ok);
            assert_eq!(acacia_runtime_texture_apply(rt_blue), StatusCode::Ok);
            let blue_ref = FfiTextureRef::from(texture_ref_from_parts(TextureRefParts::RuntimeTexture(rt_blue)));
            assert_eq!(acacia_graphics_blit(Some(&blue_ref), src_render), StatusCode::Ok);
            let render_ref = FfiTextureRef::from(texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(
                src_render,
            )));
            assert_eq!(acacia_graphics_blit(Some(&render_ref), dst), StatusCode::Ok);
            scope.with_mut(|w| assert_solid(&read_rt(w, dst), [0, 0, 255, 255], 2, "render texture blue"));

            // 3. Imported Texture asset (4x4 green) -> destination RuntimeRenderTexture,
            // and verify the temporary uploaded TextureStore slot is destroyed after blit.
            let free_slot_index = scope.with_mut(|w| {
                let gpu = w.resource::<GpuDevice>().clone();
                let mut textures = w.resource_mut::<TextureStore>();
                let probe = textures.create(
                    &gpu,
                    &TextureDescriptor::new(
                        Extent3d {
                            width: 1,
                            height: 1,
                            depth_or_array_layers: 1,
                        },
                        TextureDimension::D2,
                        TextureFormat::Rgba8Unorm,
                        TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
                    )
                    .with_label("blit_slot_probe"),
                );
                let index = probe.index();
                textures.destroy(probe).unwrap();
                index
            });
            let asset_ref = FfiTextureRef::from(texture_ref_from_parts(TextureRefParts::Texture(asset_id)));
            assert_eq!(acacia_graphics_blit(Some(&asset_ref), dst), StatusCode::Ok);
            scope.with_mut(|w| {
                assert_solid(&read_rt(w, dst), [0, 255, 0, 255], 2, "imported asset green");
                let gpu = w.resource::<GpuDevice>().clone();
                let mut textures = w.resource_mut::<TextureStore>();
                let reused = textures.create(
                    &gpu,
                    &TextureDescriptor::new(
                        Extent3d {
                            width: 1,
                            height: 1,
                            depth_or_array_layers: 1,
                        },
                        TextureDimension::D2,
                        TextureFormat::Rgba8Unorm,
                        TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
                    )
                    .with_label("blit_slot_check"),
                );
                assert_eq!(
                    reused.index(),
                    free_slot_index,
                    "temporary imported texture uploaded for blit must be destroyed after blit"
                );
                textures.destroy(reused).unwrap();
            });

            // 4. RenderTexture -> destination RuntimeRenderTexture (write yellow into the asset's target first).
            let rt_asset_ref = FfiTextureRef::from(texture_ref_from_parts(TextureRefParts::RenderTexture(rt_asset_id)));
            let asset_target_bits = scope.with_mut(|w| {
                let gpu_id = acacia_render::resolve_sampled(
                    w,
                    texture_ref_from_parts(TextureRefParts::RenderTexture(rt_asset_id)),
                    acacia_core::TextureColorSpace::Srgb,
                )
                .expect("resolve render texture asset");
                let yellow = solid([255, 255, 0, 255], 16);
                let gpu = w.resource::<GpuDevice>().clone();
                w.resource::<TextureStore>()
                    .write(
                        &gpu,
                        gpu_id,
                        &yellow,
                        acacia_rhi::BufferDataLayout {
                            offset: 0,
                            bytes_per_row: Some(16),
                            rows_per_image: Some(4),
                        },
                        Extent3d {
                            width: 4,
                            height: 4,
                            depth_or_array_layers: 1,
                        },
                    )
                    .unwrap();
                match acacia_render::render_texture_asset::resolve_camera_target(
                    w,
                    texture_ref_from_parts(TextureRefParts::RenderTexture(rt_asset_id)),
                ) {
                    acacia_render::render_texture_asset::CameraTargetTexture::RuntimeRenderTexture(bits) => bits,
                    other => panic!("expected resolved render asset target, got {other:?}"),
                }
            });
            assert_eq!(acacia_graphics_blit(Some(&rt_asset_ref), dst), StatusCode::Ok);
            scope.with_mut(|w| assert_solid(&read_rt(w, dst), [255, 255, 0, 255], 2, "render asset yellow"));
            // Blitting a RenderTexture onto its own backing target is refused as source == dest.
            assert_eq!(
                acacia_graphics_blit(Some(&rt_asset_ref), asset_target_bits),
                StatusCode::InvalidArgument
            );

            // 5. Mid-grey linear Rgba8Unorm -> Rgba8UnormSrgb target brightens (linear 128/255 -> sRGB ~188).
            let (st, rt_grey) =
                out_value(|out| acacia_runtime_texture_create(4, 4, GpuTextureFormat::Rgba8Unorm as u8, out));
            assert_eq!(st, StatusCode::Ok);
            let grey_bytes = solid([128, 128, 128, 255], 16);
            // SAFETY: `grey_bytes` has `grey_bytes.len()` readable bytes.
            let set_grey =
                unsafe { acacia_runtime_texture_set_pixels(rt_grey, grey_bytes.as_ptr(), grey_bytes.len() as i32) };
            assert_eq!(set_grey, StatusCode::Ok);
            assert_eq!(acacia_runtime_texture_apply(rt_grey), StatusCode::Ok);
            let grey_ref = FfiTextureRef::from(texture_ref_from_parts(TextureRefParts::RuntimeTexture(rt_grey)));
            assert_eq!(acacia_graphics_blit(Some(&grey_ref), dst), StatusCode::Ok);
            scope.with_mut(|w| {
                let pixels = read_rt(w, dst);
                assert!(
                    pixels[0] >= 184 && pixels[0] <= 192,
                    "linear mid-grey (128) blitted into sRGB target must encode brighter (~188), got {:?}",
                    &pixels[0..4]
                );
                assert_solid(&pixels, [pixels[0], pixels[0], pixels[0], 255], 2, "mid-grey uniform");
            });

            // 6. Refusals on a live device: nil, same target, dead source, unloaded asset, dead dest.
            let nil_ref = FfiTextureRef::default();
            assert_eq!(acacia_graphics_blit(Some(&nil_ref), dst), StatusCode::InvalidArgument);
            let same_ref = FfiTextureRef::from(texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(dst)));
            assert_eq!(acacia_graphics_blit(Some(&same_ref), dst), StatusCode::InvalidArgument);
            let missing_asset = FfiTextureRef::from(texture_ref_from_parts(TextureRefParts::Texture(AssetId::new())));
            assert_eq!(acacia_graphics_blit(Some(&missing_asset), dst), StatusCode::NotReady);
            assert_eq!(acacia_runtime_texture_destroy(rt_red), StatusCode::Ok);
            assert_eq!(
                acacia_graphics_blit(Some(&runtime_ref), dst),
                StatusCode::InvalidArgument
            );
            assert_eq!(acacia_graphics_blit(Some(&blue_ref), 0), StatusCode::InvalidArgument);
        })
        .expect("no world is bound");
    }

    if let Some(gpu) = world.remove_resource::<GpuDevice>() {
        gpu.poll_and_destroy().expect("blit GPU resources retire");
    }
}

#[test]
fn device_limits_match_real_gpu_and_active_msaa_reports_lowered_count() {
    use acacia_app::App;
    use acacia_render::{Graphics, MsaaSampleCount, RenderCorePlugin, RenderTargetSettings};
    use acacia_rendering_ffi::graphics_options::{
        acacia_graphics_get_active_msaa_sample_count, acacia_graphics_get_device_limits,
        acacia_graphics_get_msaa_sample_count,
    };
    use acacia_rhi::TextureFormatFeatures;
    use acacia_scripting_core::types::FfiGraphicsDeviceLimits;

    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let expected = gpu.limits().clone();
    let capabilities = gpu.capabilities().clone();

    // Pick a format on the real device that lacks 8x MSAA so fit_render_target_to_device lowers 8x.
    let unsupported_8x_format = capabilities
        .formats
        .iter()
        .find(|cap| !cap.features.contains(TextureFormatFeatures::MULTISAMPLE_X8))
        .map(|cap| cap.format)
        .unwrap_or(TextureFormat::Rgba8Snorm);

    let mut app = App::new();
    app.add_plugin(RenderCorePlugin);
    app.world.insert_resource(gpu);
    let mut graphics = Graphics::default();
    graphics.set_msaa_sample_count(Some(MsaaSampleCount::Eight));
    app.world.insert_resource(graphics);
    // Run EarlyUpdate once so apply_graphics_options records the Eight request,
    // then install the format that cannot serve 8x and run EarlyUpdate again so
    // fit_render_target_to_device lowers the active sample count on the real GPU.
    app.run_frame(acacia_app::FrameExecution::UpdateOnly);
    app.world.insert_resource(RenderTargetSettings {
        hdr_format: unsupported_8x_format,
        sample_count: 8,
        ..RenderTargetSettings::default()
    });
    app.run_frame(acacia_app::FrameExecution::UpdateOnly);

    {
        let _guard = WORLD_PTR_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        enter_world(&mut app.world, |_| {
            let mut raw = FfiGraphicsDeviceLimits {
                max_uniform_buffer_binding_size: 0,
                max_storage_buffer_binding_size: 0,
                max_buffer_size: 0,
                max_texture_dimension_1d: 0,
                max_texture_dimension_2d: 0,
                max_texture_dimension_3d: 0,
                max_texture_array_layers: 0,
                max_bind_groups: 0,
                max_bindings_per_bind_group: 0,
                max_sampled_textures_per_shader_stage: 0,
                max_samplers_per_shader_stage: 0,
                max_storage_buffers_per_shader_stage: 0,
                max_storage_textures_per_shader_stage: 0,
                max_uniform_buffers_per_shader_stage: 0,
                min_uniform_buffer_offset_alignment: 0,
                min_storage_buffer_offset_alignment: 0,
                max_vertex_buffers: 0,
                max_vertex_attributes: 0,
                max_vertex_buffer_array_stride: 0,
                max_color_attachments: 0,
                max_compute_workgroup_storage_size: 0,
                max_compute_workgroup_size_x: 0,
                max_compute_workgroup_size_y: 0,
                max_compute_workgroup_size_z: 0,
                max_compute_invocations_per_workgroup: 0,
                max_compute_workgroups_per_dimension: 0,
                _pad: 0,
            };
            let status = acacia_graphics_get_device_limits((&mut raw).into());
            assert_eq!(status, StatusCode::Ok);
            assert_eq!(raw.max_texture_dimension_1d, expected.max_texture_dimension_1d);
            assert_eq!(raw.max_texture_dimension_2d, expected.max_texture_dimension_2d);
            assert_eq!(raw.max_texture_dimension_3d, expected.max_texture_dimension_3d);
            assert_eq!(raw.max_texture_array_layers, expected.max_texture_array_layers);
            assert_eq!(raw.max_bind_groups, expected.max_bind_groups);
            assert_eq!(raw.max_bindings_per_bind_group, expected.max_bindings_per_bind_group);
            assert_eq!(
                raw.max_sampled_textures_per_shader_stage,
                expected.max_sampled_textures_per_shader_stage
            );
            assert_eq!(
                raw.max_samplers_per_shader_stage,
                expected.max_samplers_per_shader_stage
            );
            assert_eq!(
                raw.max_storage_buffers_per_shader_stage,
                expected.max_storage_buffers_per_shader_stage
            );
            assert_eq!(
                raw.max_storage_textures_per_shader_stage,
                expected.max_storage_textures_per_shader_stage
            );
            assert_eq!(
                raw.max_uniform_buffers_per_shader_stage,
                expected.max_uniform_buffers_per_shader_stage
            );
            assert_eq!(
                raw.max_uniform_buffer_binding_size,
                expected.max_uniform_buffer_binding_size
            );
            assert_eq!(
                raw.max_storage_buffer_binding_size,
                expected.max_storage_buffer_binding_size
            );
            assert_eq!(
                raw.min_uniform_buffer_offset_alignment,
                expected.min_uniform_buffer_offset_alignment
            );
            assert_eq!(
                raw.min_storage_buffer_offset_alignment,
                expected.min_storage_buffer_offset_alignment
            );
            assert_eq!(raw.max_buffer_size, expected.max_buffer_size);
            assert_eq!(raw.max_vertex_buffers, expected.max_vertex_buffers);
            assert_eq!(raw.max_vertex_attributes, expected.max_vertex_attributes);
            assert_eq!(
                raw.max_vertex_buffer_array_stride,
                expected.max_vertex_buffer_array_stride
            );
            assert_eq!(raw.max_color_attachments, expected.max_color_attachments);
            assert_eq!(
                raw.max_compute_workgroup_storage_size,
                expected.max_compute_workgroup_storage_size
            );
            assert_eq!(raw.max_compute_workgroup_size_x, expected.max_compute_workgroup_size[0]);
            assert_eq!(raw.max_compute_workgroup_size_y, expected.max_compute_workgroup_size[1]);
            assert_eq!(raw.max_compute_workgroup_size_z, expected.max_compute_workgroup_size[2]);
            assert_eq!(
                raw.max_compute_invocations_per_workgroup,
                expected.max_compute_invocations_per_workgroup
            );
            assert_eq!(
                raw.max_compute_workgroups_per_dimension,
                expected.max_compute_workgroups_per_dimension
            );
            assert_eq!(raw._pad, 0);

            let (req_status, requested) = out_value(|out| acacia_graphics_get_msaa_sample_count(out));
            let (act_status, active) = out_value(|out| acacia_graphics_get_active_msaa_sample_count(out));
            assert_eq!(req_status, StatusCode::Ok);
            assert_eq!(act_status, StatusCode::Ok);
            assert_eq!(requested, 8, "requested MSAA count must stay 8");
            assert!(
                matches!(active, 1 | 2 | 4) && active < requested,
                "active MSAA count must report lowered value below 8, got {active}"
            );
        })
        .expect("no world is bound");
    }

    if let Some(gpu) = app.world.remove_resource::<GpuDevice>() {
        gpu.poll_and_destroy().expect("device limits GPU resources retire");
    }
}

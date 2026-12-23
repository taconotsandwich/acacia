use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use acacia_core::Entity;
use acacia_ecs::{Resource, World};
use acacia_ffi_abi::{Out, out_value};
use acacia_gpu::readback::ReadbackRegistry;
use acacia_gpu::runtime_texture::RuntimeTextureRegistry;
use acacia_gpu::{
    BindGroupStore, BufferPool, BufferStore, GpuDevice, PipelineCache, ReadbackStatus, SamplerCache,
    TextureFormat as GpuTextureFormat, TexturePool, TextureStore,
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
                    acacia_screen_capture_poll(handle, Out::from(&mut polled)),
                    StatusCode::Ok
                );
                if polled != ReadbackStatus::Pending as u8 || Instant::now() >= deadline {
                    break polled;
                }
                std::thread::sleep(Duration::from_millis(1));
            };
            assert_eq!(status, ReadbackStatus::Done as u8);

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
            // SAFETY: all local buffers are valid writable storage.
            let status = unsafe {
                acacia_render_pipeline_event_get_camera(
                    Out::from(&mut entity),
                    Out::from(&mut cam_kind),
                    Out::from(&mut w),
                    Out::from(&mut h),
                    Out::from(&mut mask),
                    Out::from(&mut clear),
                    Out::from(&mut flags),
                    vp.as_mut_ptr(),
                    renderer.as_mut_ptr(),
                )
            };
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

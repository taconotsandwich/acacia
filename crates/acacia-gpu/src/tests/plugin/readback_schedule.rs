use std::time::{Duration, Instant};

use acacia_app::FrameExecution;

use super::*;
#[cfg(feature = "compute")]
use crate::ComputeBufferType;
use crate::TextureFormat;
#[cfg(feature = "compute")]
use crate::readback::{BufferReadbackQueue, ReadbackRegistry, ReadbackStatus};
use crate::readback::{GpuReadbackRequest, TextureReadbackQueue};
use crate::test_helpers::backend::Fixture;

fn wait_for_script_request(request: &GpuReadbackRequest) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !request.done() && !request.has_error() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[cfg(feature = "compute")]
fn wait_for_registry_request(app: &mut App, handle: crate::ReadbackHandle) -> ReadbackStatus {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let status = app.world.resource_mut::<ReadbackRegistry>().poll(handle, None).unwrap();
        if status != ReadbackStatus::Pending || Instant::now() >= deadline {
            return status;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn assert_cycle_panic(result: std::thread::Result<()>, context: &str) {
    let payload = result.expect_err(context);
    let message = payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("<non-string panic>");
    assert!(
        message.contains("cycle detected in system set ordering constraints"),
        "{context}; got unexpected panic: {message}"
    );
}

#[test]
fn unrendered_frames_submit_texture_readbacks_and_drain_dropped_textures() {
    let fixture = Fixture::with_resources();
    fixture.raw.state().map_bytes = vec![0x5A; 1024];
    let mut app = App::new();
    GpuPlugin::insert_device(&mut app, fixture.gpu.clone());

    for frame in 0..3 {
        let rt = app
            .world
            .resource_mut::<RuntimeRenderTextureRegistry>()
            .create(2, 2, TextureFormat::Rgba8UnormSrgb)
            .unwrap();
        let tex_req = app.world.resource_mut::<TextureReadbackQueue>().enqueue(rt);
        app.world
            .resource::<RuntimeRenderTextureRegistry>()
            .dropped_handles()
            .push(rt);

        app.run_frame(FrameExecution::UpdateOnly);
        app.end_unrendered_frame();

        assert!(
            app.world.resource::<TextureReadbackQueue>().is_empty(),
            "unrendered frame {frame} must drain TextureReadbackQueue"
        );
        wait_for_script_request(&tex_req);
        assert!(
            tex_req.done(),
            "unrendered frame {frame} texture readback must complete"
        );
        assert!(
            app.world.resource::<RuntimeRenderTextureRegistry>().get(rt).is_none(),
            "unrendered frame {frame} must release dropped render texture"
        );
    }
}

#[test]
fn post_render_schedule_orders_texture_readback_before_texture_release() {
    let fixture = Fixture::with_resources();
    fixture.raw.state().map_bytes = vec![0x3C; 1024];
    let mut app = App::new();
    GpuPlugin::insert_device(&mut app, fixture.gpu.clone());

    let rt = app
        .world
        .resource_mut::<RuntimeRenderTextureRegistry>()
        .create(2, 2, TextureFormat::Rgba8UnormSrgb)
        .unwrap();
    let tex_req = app.world.resource_mut::<TextureReadbackQueue>().enqueue(rt);
    app.world
        .resource::<RuntimeRenderTextureRegistry>()
        .dropped_handles()
        .push(rt);

    app.update();

    wait_for_script_request(&tex_req);
    assert!(
        tex_req.done(),
        "TextureReadback must copy before TextureRelease drops the texture"
    );
    assert!(app.world.resource::<RuntimeRenderTextureRegistry>().get(rt).is_none());

    let texture_reverse = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let f = Fixture::with_resources();
        let mut a = App::new();
        GpuPlugin::insert_device(&mut a, f.gpu.clone());
        a.schedule
            .configure_set_order(Phase::PostRender, "TextureRelease", "TextureReadback");
        a.update();
    }));
    assert_cycle_panic(
        texture_reverse,
        "GpuPlugin must order TextureReadback before TextureRelease in PostRender",
    );
}

#[cfg(feature = "compute")]
#[test]
fn unrendered_frames_submit_readbacks_and_drain_dropped_objects() {
    let fixture = Fixture::with_resources();
    fixture.raw.state().map_bytes = vec![0x5A; 1024];
    let mut app = App::new();
    GpuPlugin::insert_device(&mut app, fixture.gpu.clone());
    app.add_plugin(GpuComputePlugin);

    for frame in 0..3 {
        let buf = app
            .world
            .resource_mut::<ComputeBufferRegistry>()
            .create(4, 1, ComputeBufferType::Raw)
            .unwrap();
        let rt = app
            .world
            .resource_mut::<RuntimeRenderTextureRegistry>()
            .create(2, 2, TextureFormat::Rgba8UnormSrgb)
            .unwrap();

        let buf_req = app.world.resource_mut::<BufferReadbackQueue>().enqueue(buf);
        let tex_req = app.world.resource_mut::<TextureReadbackQueue>().enqueue(rt);
        let reg_buf = app.world.resource_mut::<ReadbackRegistry>().request_pending();
        app.world
            .resource_mut::<BufferReadbackQueue>()
            .enqueue_registry(buf, reg_buf);
        let reg_tex = app.world.resource_mut::<ReadbackRegistry>().request_pending();
        app.world
            .resource_mut::<TextureReadbackQueue>()
            .enqueue_registry(rt, reg_tex);

        app.world
            .resource::<ComputeBufferRegistry>()
            .dropped_handles()
            .push(buf);
        app.world
            .resource::<RuntimeRenderTextureRegistry>()
            .dropped_handles()
            .push(rt);

        app.run_frame(FrameExecution::UpdateOnly);
        app.end_unrendered_frame();

        assert!(
            app.world.resource::<BufferReadbackQueue>().is_empty(),
            "unrendered frame {frame} must drain BufferReadbackQueue"
        );
        assert!(
            app.world.resource::<TextureReadbackQueue>().is_empty(),
            "unrendered frame {frame} must drain TextureReadbackQueue"
        );

        wait_for_script_request(&buf_req);
        wait_for_script_request(&tex_req);
        assert!(buf_req.done(), "unrendered frame {frame} buffer readback must complete");
        assert!(
            tex_req.done(),
            "unrendered frame {frame} texture readback must complete"
        );
        assert_eq!(wait_for_registry_request(&mut app, reg_buf), ReadbackStatus::Done);
        assert_eq!(wait_for_registry_request(&mut app, reg_tex), ReadbackStatus::Done);
        assert!(app.world.resource_mut::<ReadbackRegistry>().release(reg_buf));
        assert!(app.world.resource_mut::<ReadbackRegistry>().release(reg_tex));

        assert!(
            app.world.resource::<ComputeBufferRegistry>().get(buf).is_none(),
            "unrendered frame {frame} must release dropped compute buffer"
        );
        assert!(
            app.world.resource::<RuntimeRenderTextureRegistry>().get(rt).is_none(),
            "unrendered frame {frame} must release dropped render texture"
        );
    }
}

#[cfg(feature = "compute")]
#[test]
fn post_render_schedule_orders_readbacks_before_release() {
    let fixture = Fixture::with_resources();
    fixture.raw.state().map_bytes = vec![0x3C; 1024];
    let mut app = App::new();
    GpuPlugin::insert_device(&mut app, fixture.gpu.clone());
    app.add_plugin(GpuComputePlugin);

    let buf = app
        .world
        .resource_mut::<ComputeBufferRegistry>()
        .create(4, 1, ComputeBufferType::Raw)
        .unwrap();
    let buf_req = app.world.resource_mut::<BufferReadbackQueue>().enqueue(buf);
    app.world
        .resource::<ComputeBufferRegistry>()
        .dropped_handles()
        .push(buf);

    app.update();

    wait_for_script_request(&buf_req);
    assert!(
        buf_req.done(),
        "BufferReadback must copy before ComputeRelease drops the buffer"
    );
    assert!(app.world.resource::<ComputeBufferRegistry>().get(buf).is_none());

    let buffer_reverse = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let f = Fixture::with_resources();
        let mut a = App::new();
        GpuPlugin::insert_device(&mut a, f.gpu.clone());
        a.add_plugin(GpuComputePlugin);
        a.schedule
            .configure_set_order(Phase::PostRender, "ComputeRelease", "BufferReadback");
        a.update();
    }));
    assert_cycle_panic(
        buffer_reverse,
        "GpuComputePlugin must order BufferReadback before ComputeRelease in PostRender",
    );

    // TextureReadback and ComputeRelease are independent sets in PostRender.
    let f = Fixture::with_resources();
    let mut a = App::new();
    GpuPlugin::insert_device(&mut a, f.gpu.clone());
    a.add_plugin(GpuComputePlugin);
    a.schedule
        .configure_set_order(Phase::PostRender, "ComputeRelease", "TextureReadback");
    a.update();
}

#[cfg(feature = "compute")]
#[test]
fn update_only_frames_read_back_before_release_whatever_the_registration_order() {
    let fixture = Fixture::with_resources();
    fixture.raw.state().map_bytes = vec![0x5A; 1024];
    let mut app = App::new();
    GpuPlugin::insert_device(&mut app, fixture.gpu.clone());
    // A host may register a ComputeRelease drain before GpuComputePlugin
    // registers BufferReadback.
    app.schedule
        .add_frame_end_system_to_set("ComputeRelease", drain_dropped_compute_objects_system);
    app.add_plugin(GpuComputePlugin);

    let buf = app
        .world
        .resource_mut::<ComputeBufferRegistry>()
        .create(4, 1, ComputeBufferType::Raw)
        .unwrap();
    let buf_req = app.world.resource_mut::<BufferReadbackQueue>().enqueue(buf);
    app.world
        .resource::<ComputeBufferRegistry>()
        .dropped_handles()
        .push(buf);

    app.run_frame(FrameExecution::UpdateOnly);
    app.end_unrendered_frame();

    wait_for_script_request(&buf_req);
    assert!(
        buf_req.done(),
        "an update-only frame must run BufferReadback before ComputeRelease drops the buffer"
    );
    assert!(app.world.resource::<ComputeBufferRegistry>().get(buf).is_none());
}

#[cfg(feature = "compute")]
#[test]
fn in_memory_fixture_round_trips_buffer_and_texture_readback_bytes() {
    let fixture = Fixture::with_memory();
    let mut app = App::new();
    GpuPlugin::insert_device(&mut app, fixture.gpu.clone());
    app.add_plugin(GpuComputePlugin);

    let buf = app
        .world
        .resource_mut::<ComputeBufferRegistry>()
        .create(4, 1, ComputeBufferType::Raw)
        .unwrap();
    assert!(
        app.world
            .resource_mut::<ComputeBufferRegistry>()
            .set_data(buf, &[11, 22, 33, 44])
    );
    let buf_req = app.world.resource_mut::<BufferReadbackQueue>().enqueue(buf);
    app.world
        .resource::<ComputeBufferRegistry>()
        .dropped_handles()
        .push(buf);

    let rt = app
        .world
        .resource_mut::<RuntimeRenderTextureRegistry>()
        .create(2, 1, TextureFormat::Rgba8UnormSrgb)
        .unwrap();
    let pixels = [10u8, 20, 30, 255, 40, 50, 60, 255];
    app.world.resource_scope::<TextureStore, _>(|world, mut textures| {
        let mut reg = world.resource_mut::<RuntimeRenderTextureRegistry>();
        let target = reg.ensure_gpu_target(rt, &fixture.gpu, &mut textures).unwrap();
        let tex = textures.texture(target.color_texture).unwrap();
        fixture
            .gpu
            .write_texture(
                crate::api::TexelCopyTextureInfo {
                    texture: tex,
                    mip_level: 0,
                    origin: acacia_rhi::Origin3d::default(),
                    aspect: acacia_rhi::TextureAspect::All,
                },
                &pixels,
                acacia_rhi::BufferDataLayout {
                    offset: 0,
                    bytes_per_row: Some(8),
                    rows_per_image: Some(1),
                },
                acacia_rhi::Extent3d {
                    width: 2,
                    height: 1,
                    depth_or_array_layers: 1,
                },
            )
            .unwrap();
    });
    let tex_req = app.world.resource_mut::<TextureReadbackQueue>().enqueue(rt);
    app.world
        .resource::<RuntimeRenderTextureRegistry>()
        .dropped_handles()
        .push(rt);

    app.update();

    wait_for_script_request(&buf_req);
    wait_for_script_request(&tex_req);
    assert!(buf_req.done());
    assert!(tex_req.done());
    assert_eq!(buf_req.get_data().unwrap().collect::<Vec<_>>(), vec![11, 22, 33, 44]);
    assert_eq!(tex_req.get_data().unwrap().collect::<Vec<_>>(), pixels.to_vec());
    assert!(app.world.resource::<ComputeBufferRegistry>().get(buf).is_none());
    assert!(app.world.resource::<RuntimeRenderTextureRegistry>().get(rt).is_none());
}

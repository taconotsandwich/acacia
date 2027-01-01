use acacia_ecs::World;
use acacia_ffi_abi::Out;
use acacia_gpu::TextureFormat;
use acacia_gpu::runtime_render_texture::RuntimeRenderTextureRegistry;
use acacia_gpu::runtime_texture::RuntimeTextureRegistry;
use acacia_rhi::GraphicsLimits;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::*;
use crate::texture::acacia_runtime_render_texture_create;

#[test]
fn texture_creation_reports_why_a_size_is_refused() {
    let mut world = World::new();
    world.insert_resource(RuntimeTextureRegistry::new());
    world.insert_resource(RuntimeRenderTextureRegistry::new());
    let limit = GraphicsLimits::default().max_texture_dimension_2d;
    enter_world(&mut world, |_| {
        let mut handle = 0_u64;
        let refused = [
            (
                0,
                4,
                TextureFormat::Rgba8Unorm,
                "a non-zero width and height".to_owned(),
            ),
            (
                4,
                4,
                TextureFormat::Rgba32Float,
                "is not a runtime texture format".to_owned(),
            ),
            (
                u32::MAX,
                u32::MAX,
                TextureFormat::Rgba16Float,
                "more bytes than this machine can address".to_owned(),
            ),
            (
                limit + 1,
                1,
                TextureFormat::R8Unorm,
                format!("{limit} texels on a side"),
            ),
        ];
        for (width, height, format, reason) in refused {
            assert_eq!(
                acacia_runtime_texture_create(width, height, format as u8, Out::from(&mut handle)),
                StatusCode::InvalidArgument
            );
            assert!(peek_last_error().contains(&reason), "{}", peek_last_error());
            assert_eq!(handle, 0);
        }
        assert_eq!(
            acacia_runtime_texture_create(limit, 1, TextureFormat::R8Unorm as u8, Out::from(&mut handle)),
            StatusCode::Ok
        );
        assert_ne!(handle, 0);

        let mut target = 0_u64;
        assert_eq!(
            acacia_runtime_render_texture_create(
                limit + 1,
                1,
                TextureFormat::Rgba8UnormSrgb as u8,
                Out::from(&mut target)
            ),
            StatusCode::InvalidArgument
        );
        assert!(
            peek_last_error().contains(&format!("at most {limit} texels")),
            "{}",
            peek_last_error()
        );
        assert_eq!(target, 0);
    })
    .expect("no world is bound");
}

#[test]
fn off_thread_texture_destroy_routes_to_owning_world_and_survives_world_drop() {
    use acacia_app::App;
    use acacia_gpu::plugin::drain_dropped_textures_system;

    use crate::texture::acacia_runtime_render_texture_destroy;

    let mut app_a = App::new();
    app_a.add_resource(RuntimeTextureRegistry::new());
    app_a.add_resource(RuntimeRenderTextureRegistry::new());
    app_a
        .schedule
        .add_frame_end_system_to_set("TextureRelease", drain_dropped_textures_system);

    let mut app_b = App::new();
    app_b.add_resource(RuntimeTextureRegistry::new());
    app_b.add_resource(RuntimeRenderTextureRegistry::new());
    app_b
        .schedule
        .add_frame_end_system_to_set("TextureRelease", drain_dropped_textures_system);

    let (rt_a, target_a) = enter_world(&mut app_a.world, |_| {
        let mut rt = 0_u64;
        let mut target = 0_u64;
        assert_eq!(
            acacia_runtime_texture_create(4, 4, TextureFormat::Rgba8Unorm as u8, Out::from(&mut rt)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_runtime_render_texture_create(4, 4, TextureFormat::Rgba8UnormSrgb as u8, Out::from(&mut target)),
            StatusCode::Ok
        );
        (rt, target)
    })
    .expect("no world is bound");

    let (rt_b, target_b) = enter_world(&mut app_b.world, |_| {
        let mut rt = 0_u64;
        let mut target = 0_u64;
        assert_eq!(
            acacia_runtime_texture_create(4, 4, TextureFormat::Rgba8Unorm as u8, Out::from(&mut rt)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_runtime_render_texture_create(4, 4, TextureFormat::Rgba8UnormSrgb as u8, Out::from(&mut target)),
            StatusCode::Ok
        );
        (rt, target)
    })
    .expect("no world is bound");

    // Off-thread destroy (simulating the CLR finalizer thread with no bound world).
    let (rt_status, target_status, bogus_rt_status, bogus_target_status) = std::thread::spawn(move || {
        (
            acacia_runtime_texture_destroy(rt_a),
            acacia_runtime_render_texture_destroy(target_a),
            acacia_runtime_texture_destroy(1 << 32),
            acacia_runtime_render_texture_destroy(0),
        )
    })
    .join()
    .unwrap();
    assert_eq!(rt_status, StatusCode::Ok);
    assert_eq!(target_status, StatusCode::Ok);
    assert_eq!(bogus_rt_status, StatusCode::InternalError);
    assert_eq!(bogus_target_status, StatusCode::InternalError);

    // Updating world B does not touch world B's textures or drain world A's handles.
    app_b.update();
    assert!(
        app_b
            .world
            .resource::<RuntimeTextureRegistry>()
            .get(Handle::from_bits(rt_b).unwrap())
            .is_some()
    );
    assert!(
        app_b
            .world
            .resource::<RuntimeRenderTextureRegistry>()
            .get(Handle::from_bits(target_b).unwrap())
            .is_some()
    );
    assert!(
        app_a
            .world
            .resource::<RuntimeTextureRegistry>()
            .get(Handle::from_bits(rt_a).unwrap())
            .is_some()
    );

    // Updating world A drains both finalized textures.
    app_a.update();
    assert!(
        app_a
            .world
            .resource::<RuntimeTextureRegistry>()
            .get(Handle::from_bits(rt_a).unwrap())
            .is_none()
    );
    assert!(
        app_a
            .world
            .resource::<RuntimeRenderTextureRegistry>()
            .get(Handle::from_bits(target_a).unwrap())
            .is_none()
    );

    // Finalizing after the owning world has already been dropped succeeds cleanly.
    drop(app_b);
    let (late_rt, late_target) = std::thread::spawn(move || {
        (
            acacia_runtime_texture_destroy(rt_b),
            acacia_runtime_render_texture_destroy(target_b),
        )
    })
    .join()
    .unwrap();
    assert_eq!(late_rt, StatusCode::Ok);
    assert_eq!(late_target, StatusCode::Ok);
}

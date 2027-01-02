use acacia_core::engine::EntityBits;
use acacia_ffi_abi::{guard, guard_or};
use acacia_render2d::{Camera2D, PixelsPerUnit, ScreenSize};
use acacia_render3d::{Camera3D, CameraLens, ProjectionType};
use acacia_scripting_core::ffi::access::write_world;

/// Create a perspective (0), orthographic 3D (1), or 2D (2) camera without a GPU.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_tween_camera_create(kind: u8) -> u64 {
    guard(|| {
        if kind > 2 {
            return 0;
        }
        write_world(|world| {
            world.register_component::<Camera2D>("Camera2D");
            world.register_component::<Camera3D>("Camera3D");
            world.insert_resource(ScreenSize::new(800, 600));
            world.insert_resource(PixelsPerUnit::new(100.));
            let entity = world.spawn();
            if kind == 2 {
                let mut camera = Camera2D::default();
                let mut viewport = camera.viewport();
                viewport.height = 0.5;
                camera.set_viewport(viewport).expect("valid viewport");
                world.add_component(entity, camera);
            } else {
                let projection = if kind == 0 {
                    ProjectionType::Perspective
                } else {
                    ProjectionType::Orthographic
                };
                let lens = CameraLens::default()
                    .with_field_of_view(1.)
                    .with_near_clip(0.5)
                    .with_far_clip(500.);
                let camera = Camera3D::default()
                    .with_projection_type(projection)
                    .with_aspect(2.)
                    .and_then(|camera| camera.with_orthographic_size(4.))
                    .and_then(|camera| camera.with_lens(lens))
                    .expect("the fixture camera is valid");
                world.add_component(entity, camera);
            }
            (u64::from(entity.generation()) << 32) | u64::from(entity.index())
        })
        .unwrap_or(0)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_tween_camera_resize(width: u32, height: u32) -> u8 {
    guard(|| {
        write_world(|world| {
            world.insert_resource(ScreenSize::new(width, height));
            1
        })
        .unwrap_or(0)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_tween_camera_zoom(entity: u64) -> f32 {
    guard_or(
        || f32::NAN,
        || {
            acacia_scripting_core::ffi::access::read_world(|world| {
                let entity = acacia_core::Entity::new(entity as u32, (entity >> 32) as u32);
                world
                    .get_component::<Camera2D>(entity)
                    .map_or(f32::NAN, |camera| camera.zoom())
            })
            .unwrap_or(f32::NAN)
        },
    )
}

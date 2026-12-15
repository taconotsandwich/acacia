use acacia_render2d::{Camera2D, PixelsPerUnit, ScreenSize};
use acacia_render3d::{Camera3D, Projection};
use acacia_scripting_core::abi::{guard, guard_or};
use acacia_scripting_core::ffi::access::write_world;

/// Create a perspective (0), orthographic 3D (1), or 2D (2) camera without a GPU.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_scripting_core::abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_tween_camera_create(kind: u8) -> u64 {
    guard(|| {
        if kind > 2 {
            return 0;
        }
        write_world(|world| {
            world.register_component::<Camera2D>("Camera2D");
            world.register_component::<Camera3D>("Camera3D");
            world.insert_resource(ScreenSize {
                width: 800,
                height: 600,
            });
            world.insert_resource(PixelsPerUnit(100.));
            let entity = world.spawn();
            if kind == 2 {
                world.add_component(
                    entity,
                    Camera2D {
                        viewport: [0., 0., 1., 0.5],
                        ..Default::default()
                    },
                );
            } else {
                let projection = if kind == 0 {
                    Projection::Perspective {
                        fov_y: 1.,
                        aspect: 2.,
                        near: 0.5,
                        far: 500.,
                    }
                } else {
                    Projection::Orthographic {
                        left: -3.,
                        right: 5.,
                        bottom: 2.,
                        top: 6.,
                        near: 0.5,
                        far: 500.,
                    }
                };
                world.add_component(
                    entity,
                    Camera3D {
                        projection,
                        ..Default::default()
                    },
                );
            }
            (u64::from(entity.generation()) << 32) | u64::from(entity.index())
        })
        .unwrap_or(0)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_scripting_core::abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_tween_camera_resize(width: u32, height: u32) -> u8 {
    guard(|| {
        write_world(|world| {
            world.insert_resource(ScreenSize { width, height });
            1
        })
        .unwrap_or(0)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_scripting_core::abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_tween_camera_zoom(entity: u64) -> f32 {
    guard_or(
        || f32::NAN,
        || {
            acacia_scripting_core::ffi::access::read_world(|world| {
                let entity = acacia_core::Entity::new(entity as u32, (entity >> 32) as u32);
                world
                    .get_component::<Camera2D>(entity)
                    .map_or(f32::NAN, |camera| camera.zoom)
            })
            .unwrap_or(f32::NAN)
        },
    )
}

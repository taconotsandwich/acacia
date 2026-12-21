use super::error::{boundary, status};
use acacia_scripting_core::StatusCode;

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_tween_native_output_failure() -> StatusCode {
    boundary(|| {
        acacia_scripting_core::ffi::access::write_world(|world| {
            let target = acacia_tween::engine::target_output(0f32, |_, _| panic!("native output failed"));
            target
                .and_then(|target| {
                    acacia_tween::TweenClip::to(
                        target,
                        1.,
                        1.,
                        acacia_tween::TweenSettings {
                            clock: acacia_tween::TweenClock::Manual,
                            ..Default::default()
                        },
                    )
                })
                .and_then(|clip| acacia_tween::engine::clip_play(&clip, world))
                .map_or_else(status, |_| StatusCode::Ok)
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_tween_host_dispatch(callback: Option<extern "C" fn()>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        use acacia_scripting_core::ffi::world_ptr::{cross_world, with_active_world};

        boundary(|| {
            let Some(callback) = callback else {
                return StatusCode::InvalidArgument;
            };
            with_active_world(|world| {
                if let Err(error) = acacia_tween::TweenPlugin::advance_manual(world, 1.) {
                    return status(error);
                }
                if !acacia_tween::TweenPlugin::drain_callbacks(world).failures.is_empty() {
                    return StatusCode::InternalError;
                }
                cross_world(world, || callback());
                StatusCode::Ok
            })
            .unwrap_or(StatusCode::InternalError)
        })
    })
}

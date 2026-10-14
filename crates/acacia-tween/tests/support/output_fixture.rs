use super::error::{boundary, status};
use acacia_scripting_core::StatusCode;

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_tween_native_output_failure() -> StatusCode {
    boundary(|| {
        acacia_scripting_core::ffi::access::write_world(|world| {
            let target = crate::TweenTarget::output(0f32, |_, _| panic!("native output failed"));
            target
                .and_then(|target| {
                    crate::TweenClip::to(
                        target,
                        1.,
                        1.,
                        crate::TweenSettings {
                            clock: crate::TweenClock::Manual,
                            ..Default::default()
                        },
                    )
                })
                .and_then(|clip| clip.play(world))
                .map_or_else(status, |_| StatusCode::Ok)
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

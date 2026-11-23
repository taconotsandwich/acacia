use super::error::{boundary, status};
use crate::{
    TweenError, TweenValue,
    output::{OutputState, registry},
};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::{abi::ArgError, report};
use std::sync::Arc;

/// Allocate retained output value storage without accessing an engine world.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_output_create(
    kind: u8,
    x: f32,
    y: f32,
    z: f32,
    w: f32,
    mut lease: Out<'_, *mut u8>,
    mut id: Out<'_, u64>,
) -> StatusCode {
    boundary(|| {
        if lease.is_null() {
            return report("lease", ArgError::Null { len: None });
        }
        if id.is_null() {
            return report("id", ArgError::Null { len: None });
        }
        lease.reborrow().write(core::ptr::null_mut());
        id.reborrow().write(0);

        let Some(value) = TweenValue::from_components(kind, [x, y, z, w]) else {
            return status(TweenError::InvalidValue);
        };
        let state = match OutputState::new(value) {
            Ok(value) => value,
            Err(error) => return status(error),
        };
        registry::register(&state);
        id.write(state.id);
        lease.write(Arc::into_raw(state).cast_mut().cast());
        StatusCode::Ok
    })
}

/// # Safety
/// `lease` is null or one live ownership from output_create, released exactly
/// once and never concurrently with use of that same ownership.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_output_release(lease: *mut u8) -> StatusCode {
    boundary(|| {
        let pointer = lease.cast::<OutputState>();
        if pointer.is_null() {
            return StatusCode::Ok;
        }
        if !pointer.is_aligned() {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller transfers exactly one live Arc ownership.
        drop(unsafe { Arc::from_raw(pointer) });
        StatusCode::Ok
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn output_abi_validates_values_and_rejects_released_ids() {
        let mut lease = core::ptr::null_mut();
        let mut id = 0;
        {
            assert_eq!(
                acacia_tween_output_create(
                    5,
                    2.,
                    0.,
                    0.,
                    1.,
                    acacia_scripting_core::abi::Out::from(&mut lease),
                    acacia_scripting_core::abi::Out::from(&mut id)
                ),
                StatusCode::InvalidArgument
            );
            assert!(lease.is_null());
            assert_eq!(
                acacia_tween_output_create(
                    0,
                    f32::NAN,
                    0.,
                    0.,
                    0.,
                    acacia_scripting_core::abi::Out::from(&mut lease),
                    acacia_scripting_core::abi::Out::from(&mut id)
                ),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_tween_output_create(
                    4,
                    0.,
                    0.,
                    0.,
                    0.,
                    acacia_scripting_core::abi::Out::from(&mut lease),
                    acacia_scripting_core::abi::Out::from(&mut id)
                ),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_tween_output_create(
                    9,
                    0.,
                    0.,
                    0.,
                    1.,
                    acacia_scripting_core::abi::Out::from(&mut lease),
                    acacia_scripting_core::abi::Out::from(&mut id)
                ),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_tween_output_create(
                    4,
                    0.,
                    0.,
                    0.,
                    2.,
                    acacia_scripting_core::abi::Out::from(&mut lease),
                    acacia_scripting_core::abi::Out::from(&mut id)
                ),
                StatusCode::Ok
            );
        }
        assert_eq!(
            registry::resolve(id).unwrap().read(),
            TweenValue::Quat(glam::Quat::IDENTITY)
        );
        // SAFETY: consumes the ownership just returned, with no concurrent users.
        unsafe {
            assert_eq!(acacia_tween_output_release(lease), StatusCode::Ok);
        }
        assert!(matches!(
            registry::resolve(id),
            Err(TweenError::MissingBinding)
        ));
    }

    #[test]
    fn runtime_output_bindings_reject_duplicate_callback_ownership() {
        let state = OutputState::new(TweenValue::F32(0.)).unwrap();
        registry::register(&state);
        let clip = crate::TweenClip::to(
            crate::TweenTarget::<f32>::named("x").unwrap(),
            1.,
            1.,
            Default::default(),
        )
        .unwrap();
        let mut wire: serde_json::Value =
            serde_json::from_slice(&clip.serialize().unwrap()).unwrap();
        wire["nodes"][0]["target"] = serde_json::json!({"output":state.id,"output_callback":42});
        let bytes = serde_json::to_vec(&wire).unwrap();
        assert!(crate::wire::decode(&bytes).is_ok());
        assert_eq!(
            crate::TweenClip::deserialize(&bytes).unwrap_err(),
            TweenError::InvalidComposition
        );
        drop(state);
        assert_eq!(
            crate::wire::decode(&bytes).unwrap_err(),
            TweenError::MissingBinding
        );
    }

    #[test]
    fn undrained_output_transport_is_bounded_and_keeps_cleanup_and_restore_space() {
        use crate::*;
        for preview in [false, true] {
            let mut world = acacia_ecs::World::new();
            TweenPlugin::initialize(
                &mut world,
                TweenCapacity {
                    tweens: 1,
                    sequences: 1,
                    timeline_nodes: 2,
                    callbacks: 1,
                    pending_notifications: 3,
                },
            )
            .unwrap();
            let target = TweenTarget::<f32>::from_output(crate::output::OutputTarget::new(
                OutputState::new(TweenValue::F32(0.)).unwrap(),
                crate::output::OutputCallback::Managed(42),
            ));
            let clip = TweenClip::to(target, 1., 1., Default::default()).unwrap();
            if preview {
                let mut session =
                    TweenPreview::begin(&mut world, &clip, &TweenBindings::new()).unwrap();
                session.seek(0.1).unwrap();
                TweenPlugin::drain_callbacks(session.world_mut());
                assert_eq!(session.seek(0.2), Err(TweenError::CapacityExceeded));
                session.restore().unwrap();
                TweenPlugin::drain_callbacks(session.world_mut());
            } else {
                let handle = clip.play(&mut world).unwrap();
                runtime::advance(
                    &mut world,
                    0.1,
                    TweenClock::Scaled,
                    TweenUpdatePhase::Update,
                )
                .unwrap();
                TweenPlugin::drain_callbacks(&mut world);
                assert_eq!(
                    runtime::advance(
                        &mut world,
                        0.1,
                        TweenClock::Scaled,
                        TweenUpdatePhase::Update
                    ),
                    Err(TweenError::CapacityExceeded)
                );
                assert_eq!(handle.get_snapshot(&world).unwrap().elapsed, 0.1);
                handle.kill(&mut world).unwrap();
                TweenPlugin::drain_callbacks(&mut world);
            }
            let stats = TweenPlugin::get_statistics(&world);
            assert_eq!(stats.reserved_callbacks, 0);
            assert!(stats.pending_notifications <= 3);
            let queue = world.get_resource::<CompletionQueueFfi>().unwrap();
            assert_eq!(queue.pending.front().unwrap().invoke, 5);
            assert_eq!(queue.pending.back().unwrap().invoke, 0);
            if preview {
                assert_eq!(queue.pending[1].value, [0.; 4]);
            }
        }
    }
}

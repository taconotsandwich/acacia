//! C ABI for immutable definitions, retained playback leases, and callback delivery.
use acacia_core::Color;
use acacia_scripting_core::{StatusCode, ffi::access::write_world};
use acacia_value::{Value, ValueShape};
use glam::{Quat, Vec2, Vec3, Vec4};

pub(crate) fn value_shape(code: u8) -> Option<ValueShape> {
    Some(match code {
        2 => ValueShape::Float,
        3 => ValueShape::Vec2,
        4 => ValueShape::Vec3,
        5 => ValueShape::Vec4,
        6 => ValueShape::Quat,
        7 => ValueShape::Color,
        _ => return None,
    })
}

pub(crate) fn value_from_components(shape_code: u8, [x, y, z, w]: [f32; 4]) -> Option<Value> {
    if ![x, y, z, w].into_iter().all(f32::is_finite) {
        return None;
    }
    let shape = value_shape(shape_code)?;
    Some(match shape {
        ValueShape::Float => Value::from_f32(x),
        ValueShape::Vec2 => Value::Vec2(Vec2::new(x, y)),
        ValueShape::Vec3 => Value::Vec3(Vec3::new(x, y, z)),
        ValueShape::Vec4 => Value::Vec4(Vec4::new(x, y, z, w)),
        ValueShape::Quat => {
            let q = Quat::from_xyzw(x, y, z, w);
            let scale = q.x.abs().max(q.y.abs()).max(q.z.abs()).max(q.w.abs());
            if scale <= f32::MIN_POSITIVE {
                return None;
            }
            let norm = (q / scale).normalize();
            if !norm.is_finite() || norm.length_squared() <= 0.0 {
                return None;
            }
            Value::Quat(norm)
        }
        ValueShape::Color => {
            let value = Value::Color(Color::new(x, y, z, w));
            if !value.is_valid() {
                return None;
            }
            value
        }
        _ => return None,
    })
}

mod binding;
mod capacity;
mod control;
mod definition;
pub use definition::{acacia_tween_definition_create, acacia_tween_definition_play, acacia_tween_definition_release};
#[cfg(all(feature = "test-fixtures", feature = "camera-2d", feature = "camera-3d"))]
mod camera_fixture;
mod diagnostics;
mod dispatch;
mod error;
mod output;
#[cfg(all(feature = "test-fixtures", feature = "camera-2d", feature = "camera-3d"))]
pub use camera_fixture::{
    acacia_test_tween_camera_create, acacia_test_tween_camera_resize, acacia_test_tween_camera_zoom,
};
#[cfg(feature = "test-fixtures")]
#[path = "output_fixture.rs"]
pub mod output_test_fixtures;
#[cfg(feature = "test-fixtures")]
pub use output_test_fixtures::{acacia_test_tween_host_dispatch, acacia_test_tween_native_output_failure};
mod playback;
pub use output::{acacia_tween_output_create, acacia_tween_output_release};
mod preview;
mod session;
mod wait;
pub use binding::{acacia_tween_binding_register, acacia_tween_binding_resolve};
pub use capacity::{
    TweenCapacityFfi, TweenStatisticsFfi, acacia_tween_get_statistics, acacia_tween_init_capacity,
    acacia_tween_lease_observe,
};
pub use control::{acacia_tween_active_count, acacia_tween_kill_all_for_entity};
pub use diagnostics::{
    TweenAdvanceDiagnosticFfi, acacia_tween_copy_scheduled_diagnostics, acacia_tween_copy_snapshots,
};
pub use dispatch::{
    TweenCallbackFailureFfi, TweenDispatchReportFfi, acacia_tween_callback_failure,
    acacia_tween_callback_failures_release, acacia_tween_drain_callbacks, acacia_tween_reset_dispatch,
};
pub use error::acacia_tween_last_error;
pub use playback::{
    TweenIdFfi, TweenSnapshotFfi, TweenStartFfi, acacia_tween_advance, acacia_tween_advance_clock,
    acacia_tween_advance_manual, acacia_tween_clip_play, acacia_tween_clip_validate_definition, acacia_tween_dispatch,
    acacia_tween_lease_control, acacia_tween_lease_release, acacia_tween_lease_snapshot, acacia_tween_playback_control,
    acacia_tween_playback_observe, acacia_tween_playback_snapshot, acacia_tween_start,
};
pub use preview::{
    acacia_tween_preview_begin, acacia_tween_preview_release, acacia_tween_preview_restore, acacia_tween_preview_seek,
};
pub use session::{acacia_tween_reset_begin, acacia_tween_reset_end};
pub use wait::acacia_tween_lease_wait;

acacia_scripting_core::domain_ffi_exports! {
    domain: "tween",
    exports: [
        acacia_tween_definition_create, acacia_tween_definition_play, acacia_tween_definition_release,
        acacia_tween_last_error, acacia_tween_output_create, acacia_tween_output_release,
        acacia_tween_init_capacity, acacia_tween_get_statistics, acacia_tween_lease_observe,
        acacia_tween_reset_begin, acacia_tween_reset_end, acacia_tween_reset_dispatch,
        acacia_tween_drain_callbacks, acacia_tween_callback_failure, acacia_tween_callback_failures_release,
        acacia_tween_clip_validate_definition, acacia_tween_copy_snapshots, acacia_tween_copy_scheduled_diagnostics,
        acacia_tween_preview_begin, acacia_tween_preview_seek, acacia_tween_preview_restore, acacia_tween_preview_release,
        acacia_tween_binding_register, acacia_tween_binding_resolve,
        acacia_tween_clip_play, acacia_tween_start, acacia_tween_lease_release, acacia_tween_lease_snapshot, acacia_tween_lease_wait,
        acacia_tween_lease_control, acacia_tween_playback_snapshot, acacia_tween_playback_control,
        acacia_tween_playback_observe, acacia_tween_advance_manual, acacia_tween_advance, acacia_tween_advance_clock,
        acacia_tween_dispatch, acacia_tween_active_count, acacia_tween_kill_all_for_entity,
        acacia_tween_init, acacia_tween_reset,
        #[cfg(feature = "test-fixtures")]
        acacia_test_tween_native_output_failure,
        #[cfg(feature = "test-fixtures")]
        acacia_test_tween_host_dispatch,
        #[cfg(all(feature = "test-fixtures", feature = "camera-2d", feature = "camera-3d"))]
        acacia_test_tween_camera_create,
        #[cfg(all(feature = "test-fixtures", feature = "camera-2d", feature = "camera-3d"))]
        acacia_test_tween_camera_resize,
        #[cfg(all(feature = "test-fixtures", feature = "camera-2d", feature = "camera-3d"))]
        acacia_test_tween_camera_zoom,
    ],
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_init(capacity: u32) -> StatusCode {
    error::boundary(|| {
        write_world(|world| {
            acacia_tween::TweenPlugin::initialize(world, capacity).map_or_else(error::status, |()| StatusCode::Ok)
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_reset() -> StatusCode {
    error::boundary(|| {
        write_world(|world| {
            if acacia_tween::TweenPlugin::reset(world).failures.is_empty() {
                StatusCode::Ok
            } else {
                StatusCode::InternalError
            }
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

pub fn register() {
    retain_domain_ffi_exports();
}

pub mod ffi_types {
    include!("ffi_types_tween.rs");
}

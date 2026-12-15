//! C ABI exports submitting encoded 2D/3D gizmo command streams and group config.

use acacia_gizmos::{GizmoCommandDecoder, GizmoConfigStore, GizmoDepthMode, GizmoGroup, Gizmos2D, Gizmos3D};
use acacia_scripting_core::abi::{self, Out};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::{StatusCode, report};

fn no_world() -> StatusCode {
    set_last_error("no world pointer set");
    StatusCode::InternalError
}

fn ensure_gizmos_resources(world: &mut acacia_ecs::World) {
    if world.get_resource::<GizmoConfigStore>().is_none() {
        world.insert_resource(GizmoConfigStore::default());
    }
    if world.get_resource::<Gizmos2D>().is_none() {
        world.insert_resource(Gizmos2D::default());
    }
    if world.get_resource::<Gizmos3D>().is_none() {
        world.insert_resource(Gizmos3D::default());
    }
}

/// Decode and submit a binary 2D gizmo command stream into [`Gizmos2D`].
///
/// # Safety
///
/// When `len > 0`, `data` must be valid for `len` bytes for the duration of this call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_gizmos2d_submit_batch(data: *const u8, len: usize) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: caller guarantees `data` points to `len` readable bytes when `len > 0`.
        let bytes = match unsafe { abi::slice(data, len) } {
            Ok(slice) => slice,
            Err(err) => return report("data", err),
        };
        if bytes.is_empty() {
            return StatusCode::Ok;
        }
        write_world(|world| {
            ensure_gizmos_resources(world);
            let result = {
                let gizmos = world.resource_mut::<Gizmos2D>();
                GizmoCommandDecoder::decode_2d(bytes, gizmos)
            };
            match result {
                Ok(()) => StatusCode::Ok,
                Err(err) => {
                    set_last_error(&err.to_string());
                    StatusCode::InvalidArgument
                }
            }
        })
        .unwrap_or_else(no_world)
    })
}

/// Decode and submit a binary 3D gizmo command stream into [`Gizmos3D`].
///
/// # Safety
///
/// When `len > 0`, `data` must be valid for `len` bytes for the duration of this call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_gizmos3d_submit_batch(data: *const u8, len: usize) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: caller guarantees `data` points to `len` readable bytes when `len > 0`.
        let bytes = match unsafe { abi::slice(data, len) } {
            Ok(slice) => slice,
            Err(err) => return report("data", err),
        };
        if bytes.is_empty() {
            return StatusCode::Ok;
        }
        write_world(|world| {
            ensure_gizmos_resources(world);
            let result = {
                let gizmos = world.resource_mut::<Gizmos3D>();
                GizmoCommandDecoder::decode_3d(bytes, gizmos)
            };
            match result {
                Ok(()) => StatusCode::Ok,
                Err(err) => {
                    set_last_error(&err.to_string());
                    StatusCode::InvalidArgument
                }
            }
        })
        .unwrap_or_else(no_world)
    })
}

/// Enable or disable gizmo collection globally in [`GizmoConfigStore`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_gizmos_set_enabled(enabled: u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        write_world(|world| {
            ensure_gizmos_resources(world);
            world.resource_mut::<GizmoConfigStore>().set_enabled(enabled != 0);
            StatusCode::Ok
        })
        .unwrap_or_else(no_world)
    })
}

/// Read whether gizmo collection is globally enabled in [`GizmoConfigStore`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_gizmos_get_enabled(out_enabled: Out<'_, u8>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        read_world(|world| {
            let enabled = world
                .get_resource::<GizmoConfigStore>()
                .is_none_or(|cfg| cfg.is_enabled());
            out_enabled.write(u8::from(enabled));
            StatusCode::Ok
        })
        .unwrap_or_else(no_world)
    })
}

/// Enable or disable a specific [`GizmoGroup`] in [`GizmoConfigStore`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_gizmos_set_group_enabled(group: u16, enabled: u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        write_world(|world| {
            ensure_gizmos_resources(world);
            world
                .resource_mut::<GizmoConfigStore>()
                .set_group_enabled(GizmoGroup(group), enabled != 0);
            StatusCode::Ok
        })
        .unwrap_or_else(no_world)
    })
}

/// Read whether a specific [`GizmoGroup`] is enabled in [`GizmoConfigStore`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_gizmos_get_group_enabled(group: u16, out_enabled: Out<'_, u8>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        read_world(|world| {
            let enabled = world
                .get_resource::<GizmoConfigStore>()
                .is_none_or(|cfg| cfg.group(GizmoGroup(group)).enabled);
            out_enabled.write(u8::from(enabled));
            StatusCode::Ok
        })
        .unwrap_or_else(no_world)
    })
}

/// Configure per-group line width scale, opacity, and optional depth override.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_gizmos_set_group_style(
    group: u16,
    line_width_scale: f32,
    opacity: f32,
    depth_override: i32,
    occluded_alpha: f32,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if !line_width_scale.is_finite() || line_width_scale <= 0.0 {
            set_last_error("gizmo group line_width_scale must be finite and > 0");
            return StatusCode::InvalidArgument;
        }
        if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
            set_last_error("gizmo group opacity must be in 0..=1");
            return StatusCode::InvalidArgument;
        }
        let parsed_depth = if depth_override < 0 {
            if depth_override != -1 {
                set_last_error("gizmo depth_override must be -1 or 0..=2");
                return StatusCode::InvalidArgument;
            }
            None
        } else if let Ok(tag) = u8::try_from(depth_override) {
            let Some(mode) = GizmoDepthMode::from_raw(tag, occluded_alpha) else {
                set_last_error("invalid gizmo depth_override tag or occluded_alpha");
                return StatusCode::InvalidArgument;
            };
            Some(mode)
        } else {
            set_last_error("gizmo depth_override out of range");
            return StatusCode::InvalidArgument;
        };

        write_world(|world| {
            ensure_gizmos_resources(world);
            let cfg = world.resource_mut::<GizmoConfigStore>();
            let entry = cfg.group_mut(GizmoGroup(group));
            entry.line_width_scale = line_width_scale;
            entry.opacity = opacity;
            entry.depth_override = parsed_depth;
            StatusCode::Ok
        })
        .unwrap_or_else(no_world)
    })
}

/// Clear all immediate and timed gizmo batches in [`Gizmos2D`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_gizmos2d_clear() -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        write_world(|world| {
            if let Some(g2) = world.get_resource_mut::<Gizmos2D>() {
                g2.clear();
            }
            StatusCode::Ok
        })
        .unwrap_or_else(no_world)
    })
}

/// Clear all immediate and timed gizmo batches in [`Gizmos3D`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_gizmos3d_clear() -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        write_world(|world| {
            if let Some(g3) = world.get_resource_mut::<Gizmos3D>() {
                g3.clear();
            }
            StatusCode::Ok
        })
        .unwrap_or_else(no_world)
    })
}

/// Clear all immediate and timed gizmo batches in [`Gizmos2D`] and [`Gizmos3D`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_gizmos_clear() -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        write_world(|world| {
            if let Some(g2) = world.get_resource_mut::<Gizmos2D>() {
                g2.clear();
            }
            if let Some(g3) = world.get_resource_mut::<Gizmos3D>() {
                g3.clear();
            }
            StatusCode::Ok
        })
        .unwrap_or_else(no_world)
    })
}

acacia_scripting_core::domain_ffi_exports! {
    domain: "gizmos",
    exports: [
        acacia_gizmos2d_submit_batch,
        acacia_gizmos3d_submit_batch,
        acacia_gizmos_set_enabled,
        acacia_gizmos_get_enabled,
        acacia_gizmos_set_group_enabled,
        acacia_gizmos_get_group_enabled,
        acacia_gizmos_set_group_style,
        acacia_gizmos2d_clear,
        acacia_gizmos3d_clear,
        acacia_gizmos_clear,
    ],
}

pub fn register() {}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;

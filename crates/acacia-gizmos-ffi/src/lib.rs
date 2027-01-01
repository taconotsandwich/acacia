//! C ABI exports submitting encoded 2D/3D gizmo command streams and group config.

use acacia_ffi_abi::{self as abi, Out};
use acacia_gizmos::{GizmoCommandDecoder, GizmoConfig, GizmoDepthMode, GizmoGroup, Gizmos2D, Gizmos3D};
use acacia_scripting_core::checked_write::{read_resource_with, write_resource};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{StatusCode, report};

mod component_probe;
mod renderer;

pub use renderer::{
    FfiGizmoRenderer, acacia_gizmos_renderer2d_get, acacia_gizmos_renderer2d_set, acacia_gizmos_renderer2d_set_gizmo,
    acacia_gizmos_renderer3d_get, acacia_gizmos_renderer3d_set, acacia_gizmos_renderer3d_set_gizmo,
};

const GIZMO_CONFIG_OVERLAY_KEY: &str = "gizmo_config_store";
const MISSING_GIZMO_CONFIG: &str = "GizmoConfig resource not found";

fn no_world() -> StatusCode {
    set_last_error("no world pointer set");
    StatusCode::InternalError
}

fn ensure_gizmos_resources(world: &mut acacia_ecs::World) {
    if world.get_resource::<GizmoConfig>().is_none() {
        world.insert_resource(GizmoConfig::default());
    }
    if world.get_resource::<Gizmos2D>().is_none() {
        world.insert_resource(Gizmos2D::default());
    }
    if world.get_resource::<Gizmos3D>().is_none() {
        world.insert_resource(Gizmos3D::default());
    }
}

/// The depth override the C ABI form names: `-1` for none, otherwise a depth
/// mode tag, with `occluded_alpha` read by `1 = Occluded`.
fn depth_override_from_raw(tag: i32, occluded_alpha: f32) -> Result<Option<GizmoDepthMode>, &'static str> {
    if tag == -1 {
        return Ok(None);
    }
    let mode = u8::try_from(tag)
        .ok()
        .filter(|tag| *tag <= 2)
        .ok_or("gizmo depth_override must be -1 or 0..=2")?;
    acacia_gizmos::engine::depth_mode_from_raw(mode, occluded_alpha)
        .map(Some)
        .ok_or("gizmo occluded_alpha must be in 0..=1")
}

/// Decode and submit a binary 2D gizmo command stream into [`Gizmos2D`].
///
/// # Safety
///
/// When `len > 0`, `data` must be valid for `len` bytes for the duration of this call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_gizmos2d_submit_batch(data: *const u8, len: usize) -> StatusCode {
    acacia_ffi_abi::guard(|| {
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
                let mut gizmos = world.resource_mut::<Gizmos2D>();
                GizmoCommandDecoder::decode_2d(bytes, &mut gizmos)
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
    acacia_ffi_abi::guard(|| {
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
                let mut gizmos = world.resource_mut::<Gizmos3D>();
                GizmoCommandDecoder::decode_3d(bytes, &mut gizmos)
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

/// Enable or disable gizmo collection globally in [`GizmoConfig`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_gizmos_set_enabled(enabled: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if !script_commands::is_deferred() && write_world(ensure_gizmos_resources).is_none() {
            return no_world();
        }
        write_resource::<GizmoConfig, _, core::convert::Infallible>(
            GIZMO_CONFIG_OVERLAY_KEY,
            MISSING_GIZMO_CONFIG,
            |_| Ok(enabled != 0),
            acacia_gizmos::engine::apply_set_enabled,
        )
    })
}

/// Read whether gizmo collection is globally enabled in [`GizmoConfig`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_gizmos_get_enabled(out_enabled: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if script_commands::is_deferred()
            && let Ok(enabled) =
                read_resource_with(GIZMO_CONFIG_OVERLAY_KEY, MISSING_GIZMO_CONFIG, |cfg: &GizmoConfig| {
                    cfg.is_enabled()
                })
        {
            out_enabled.write(u8::from(enabled));
            return StatusCode::Ok;
        }
        read_world(|world| {
            let enabled = world.get_resource::<GizmoConfig>().is_none_or(|cfg| cfg.is_enabled());
            out_enabled.write(u8::from(enabled));
            StatusCode::Ok
        })
        .unwrap_or_else(no_world)
    })
}

/// Enable or disable a specific [`GizmoGroup`] in [`GizmoConfig`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_gizmos_set_group_enabled(group: u16, enabled: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if !script_commands::is_deferred() && write_world(ensure_gizmos_resources).is_none() {
            return no_world();
        }
        write_resource::<GizmoConfig, _, core::convert::Infallible>(
            GIZMO_CONFIG_OVERLAY_KEY,
            MISSING_GIZMO_CONFIG,
            |_| Ok((GizmoGroup(group), enabled != 0)),
            acacia_gizmos::engine::apply_set_group_enabled,
        )
    })
}

/// Read whether a specific [`GizmoGroup`] is enabled in [`GizmoConfig`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_gizmos_get_group_enabled(group: u16, out_enabled: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if script_commands::is_deferred()
            && let Ok(enabled) =
                read_resource_with(GIZMO_CONFIG_OVERLAY_KEY, MISSING_GIZMO_CONFIG, |cfg: &GizmoConfig| {
                    cfg.is_group_enabled(GizmoGroup(group))
                })
        {
            out_enabled.write(u8::from(enabled));
            return StatusCode::Ok;
        }
        read_world(|world| {
            let enabled = world
                .get_resource::<GizmoConfig>()
                .is_none_or(|cfg| cfg.is_group_enabled(GizmoGroup(group)));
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
    acacia_ffi_abi::guard(|| {
        if !script_commands::is_deferred() && write_world(ensure_gizmos_resources).is_none() {
            return no_world();
        }
        let depth_override = match depth_override_from_raw(depth_override, occluded_alpha) {
            Ok(depth_override) => depth_override,
            Err(refusal) => {
                set_last_error(refusal);
                return StatusCode::InvalidArgument;
            }
        };
        write_resource(
            GIZMO_CONFIG_OVERLAY_KEY,
            MISSING_GIZMO_CONFIG,
            |current| {
                acacia_gizmos::engine::check_set_group_style(
                    current,
                    GizmoGroup(group),
                    line_width_scale,
                    opacity,
                    depth_override,
                )
            },
            acacia_gizmos::engine::apply_set_group_style,
        )
    })
}

/// Clear all immediate and timed gizmo batches in [`Gizmos2D`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_gizmos2d_clear() -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_world(|world| {
            if let Some(mut g2) = world.get_resource_mut::<Gizmos2D>() {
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
    acacia_ffi_abi::guard(|| {
        write_world(|world| {
            if let Some(mut g3) = world.get_resource_mut::<Gizmos3D>() {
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
    acacia_ffi_abi::guard(|| {
        write_world(|world| {
            if let Some(mut g2) = world.get_resource_mut::<Gizmos2D>() {
                g2.clear();
            }
            if let Some(mut g3) = world.get_resource_mut::<Gizmos3D>() {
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
        acacia_gizmos_renderer2d_get,
        acacia_gizmos_renderer2d_set,
        acacia_gizmos_renderer2d_set_gizmo,
        acacia_gizmos_renderer3d_get,
        acacia_gizmos_renderer3d_set,
        acacia_gizmos_renderer3d_set_gizmo,
    ],
}

pub fn register() {
    struct Package;
    acacia_scripting_ffi::ffi::component_probe::register_component_probe::<Package>(component_probe::exists);
    retain_domain_ffi_exports();
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;

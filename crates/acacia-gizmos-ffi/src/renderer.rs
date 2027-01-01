use acacia_app::RenderLayerMask;
use acacia_core::Color;
use acacia_core::engine::checked_color;
use acacia_ffi_abi::{self as abi, ArgError, In, Out, required};
use acacia_gizmos::{GizmoCommandDecoder, GizmoGroup, GizmoRenderer2D, GizmoRenderer3D, engine};
use acacia_scripting_core::checked_write::{read_component_with, write_component};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

const OVERLAY_2D: &str = "acacia.gizmos.GizmoRenderer2D";
const MISSING_2D: &str = "entity does not have a GizmoRenderer2D component";
const OVERLAY_3D: &str = "acacia.gizmos.GizmoRenderer3D";
const MISSING_3D: &str = "entity does not have a GizmoRenderer3D component";

/// The FFI form of what a gizmo renderer adds to the shapes it draws;
/// `layer_mask` is the [`RenderLayerMask`]'s bits and `group` the
/// [`GizmoGroup`]'s number.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiGizmoRenderer {
    pub tint: Color,
    pub layer_mask: u32,
    pub group: u16,
}

impl FfiGizmoRenderer {
    fn checked(self) -> Result<(Color, GizmoGroup, RenderLayerMask), &'static str> {
        let tint = checked_color(&self.tint).ok_or("gizmo tint needs every channel finite and in 0..=1")?;
        Ok((tint, GizmoGroup(self.group), RenderLayerMask::new(self.layer_mask)))
    }
}

/// Read the entity's [`GizmoRenderer2D`], without its gizmo, into `out_data`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_gizmos_renderer2d_get(entity: FfiEntity, out_data: Out<'_, FfiGizmoRenderer>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_data.is_null() {
            return report("out_data", ArgError::Null { len: None });
        }
        read_component_with(
            acacia_core::Entity::from(entity),
            OVERLAY_2D,
            MISSING_2D,
            |renderer: &GizmoRenderer2D| {
                out_data.write(FfiGizmoRenderer {
                    tint: renderer.tint(),
                    layer_mask: renderer.layer_mask().value(),
                    group: renderer.group().0,
                });
                StatusCode::Ok
            },
        )
        .unwrap_or_else(|status| status)
    })
}

/// Replace the tint, group and layers of the entity's [`GizmoRenderer2D`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_gizmos_renderer2d_set(entity: FfiEntity, data: In<'_, FfiGizmoRenderer>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let data = match required(data) {
            Ok(data) => *data,
            Err(err) => return report("data", err),
        };
        write_component(
            acacia_core::Entity::from(entity),
            OVERLAY_2D,
            MISSING_2D,
            |_: &GizmoRenderer2D| data.checked(),
            engine::apply_set_renderer_style_2d,
        )
    })
}

/// Replace what the entity's [`GizmoRenderer2D`] draws with the shapes the
/// encoded command stream records. An empty stream draws nothing.
///
/// # Safety
///
/// When `len > 0`, `data` must be valid for `len` bytes for the duration of this call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_gizmos_renderer2d_set_gizmo(
    entity: FfiEntity,
    data: *const u8,
    len: usize,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: caller guarantees `data` points to `len` readable bytes when `len > 0`.
        let bytes = match unsafe { abi::slice(data, len) } {
            Ok(slice) => slice,
            Err(err) => return report("data", err),
        };
        let gizmo = if bytes.is_empty() {
            Default::default()
        } else {
            match GizmoCommandDecoder::decode_retained_2d(bytes) {
                Ok(gizmo) => gizmo,
                Err(err) => {
                    set_last_error(&err.to_string());
                    return StatusCode::InvalidArgument;
                }
            }
        };
        write_component(
            acacia_core::Entity::from(entity),
            OVERLAY_2D,
            MISSING_2D,
            |_: &GizmoRenderer2D| Ok::<_, core::convert::Infallible>(gizmo),
            engine::apply_set_renderer_gizmo_2d,
        )
    })
}

/// Read the entity's [`GizmoRenderer3D`], without its gizmo, into `out_data`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_gizmos_renderer3d_get(entity: FfiEntity, out_data: Out<'_, FfiGizmoRenderer>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_data.is_null() {
            return report("out_data", ArgError::Null { len: None });
        }
        read_component_with(
            acacia_core::Entity::from(entity),
            OVERLAY_3D,
            MISSING_3D,
            |renderer: &GizmoRenderer3D| {
                out_data.write(FfiGizmoRenderer {
                    tint: renderer.tint(),
                    layer_mask: renderer.layer_mask().value(),
                    group: renderer.group().0,
                });
                StatusCode::Ok
            },
        )
        .unwrap_or_else(|status| status)
    })
}

/// Replace the tint, group and layers of the entity's [`GizmoRenderer3D`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_gizmos_renderer3d_set(entity: FfiEntity, data: In<'_, FfiGizmoRenderer>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let data = match required(data) {
            Ok(data) => *data,
            Err(err) => return report("data", err),
        };
        write_component(
            acacia_core::Entity::from(entity),
            OVERLAY_3D,
            MISSING_3D,
            |_: &GizmoRenderer3D| data.checked(),
            engine::apply_set_renderer_style_3d,
        )
    })
}

/// Replace what the entity's [`GizmoRenderer3D`] draws with the shapes the
/// encoded command stream records. An empty stream draws nothing.
///
/// # Safety
///
/// When `len > 0`, `data` must be valid for `len` bytes for the duration of this call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_gizmos_renderer3d_set_gizmo(
    entity: FfiEntity,
    data: *const u8,
    len: usize,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: caller guarantees `data` points to `len` readable bytes when `len > 0`.
        let bytes = match unsafe { abi::slice(data, len) } {
            Ok(slice) => slice,
            Err(err) => return report("data", err),
        };
        let gizmo = if bytes.is_empty() {
            Default::default()
        } else {
            match GizmoCommandDecoder::decode_retained_3d(bytes) {
                Ok(gizmo) => gizmo,
                Err(err) => {
                    set_last_error(&err.to_string());
                    return StatusCode::InvalidArgument;
                }
            }
        };
        write_component(
            acacia_core::Entity::from(entity),
            OVERLAY_3D,
            MISSING_3D,
            |_: &GizmoRenderer3D| Ok::<_, core::convert::Infallible>(gizmo),
            engine::apply_set_renderer_gizmo_3d,
        )
    })
}

use acacia_core::Vector2;
use acacia_ffi_abi::{ArgError, Out, query_out_slice, slice};
use acacia_light2d::ShadowCaster;
use acacia_light2d::engine::{apply_set_shadow_caster_shape, check_set_shadow_caster_shape};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode, report};

use crate::component::{clear_refused, set_refused};

fn set_shape(entity: FfiEntity, new_shape: Vec<Vector2>) -> StatusCode {
    clear_refused();
    let e = acacia_core::Entity::from(entity);
    if acacia_scripting_core::script_commands::is_deferred() {
        let checked = with_world(|world| {
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return Err(StatusCode::EntityDead);
            }
            let Some(sc) = world.get_component::<ShadowCaster>(e) else {
                set_last_error("entity has no ShadowCaster component");
                return Err(StatusCode::ComponentNotFound);
            };
            let current_matches = match crate::overlays::overlay_get_shadow_caster(e) {
                Some(overlay) => overlay == new_shape,
                None => sc.shape() == new_shape.as_slice(),
            };
            match check_set_shadow_caster_shape(&sc, new_shape.clone()) {
                Ok(shape) => Ok((shape, current_matches)),
                Err(error) => {
                    set_refused(Some(error));
                    set_last_error(&error.to_string());
                    Err(StatusCode::InvalidArgument)
                }
            }
        });
        let (validated, unchanged) = match checked {
            Some(Ok(pair)) => pair,
            Some(Err(status)) => return status,
            None => {
                set_last_error("no world pointer set");
                return StatusCode::InternalError;
            }
        };
        if unchanged {
            return StatusCode::Ok;
        }
        crate::overlays::overlay_record_shadow_caster(e, validated.clone());
        acacia_scripting_ffi::domain_commands::push_domain_command(
            crate::commands::Lighting2dCommand::SetShadowCaster2D {
                entity: e,
                shape: validated,
            },
        );
        return StatusCode::Ok;
    }

    match with_world_mut(|world| {
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let validated = {
            let Some(sc) = world.get_component::<ShadowCaster>(e) else {
                set_last_error("entity has no ShadowCaster component");
                return StatusCode::ComponentNotFound;
            };
            let validated = match check_set_shadow_caster_shape(&sc, new_shape) {
                Ok(shape) => shape,
                Err(error) => {
                    set_refused(Some(error));
                    set_last_error(&error.to_string());
                    return StatusCode::InvalidArgument;
                }
            };
            if sc.shape() == validated.as_slice() {
                return StatusCode::Ok;
            }
            validated
        };
        if let Some(mut sc) = world.get_component_mut::<ShadowCaster>(e) {
            apply_set_shadow_caster_shape(&mut sc, validated);
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Read the vertices of a `ShadowCaster` component into `buf` (up to `cap`
/// vertices) and write the full vertex count to `total`. A null `buf` queries
/// only the count.
///
/// # Safety
///
/// `buf` is null for a size query, or points to `cap` writable `FfiVec2` slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_shadow_caster_get_shape(
    entity: FfiEntity,
    buf: *mut FfiVec2,
    cap: usize,
    total: Out<'_, usize>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if total.is_null() {
            return report("total", ArgError::Null { len: None });
        }
        // SAFETY: C# passes `buf` as `cap` writable vertices, or null to query the count.
        let out = match unsafe { query_out_slice(buf, cap) } {
            Ok(out) => out,
            Err(err) => return report("buf", err),
        };
        let result = with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let write = |shape: &[Vector2]| {
                total.write(shape.len());
                for (slot, vertex) in out.iter_mut().zip(shape) {
                    slot.write(FfiVec2 {
                        x: vertex.x,
                        y: vertex.y,
                    });
                }
                StatusCode::Ok
            };
            if acacia_scripting_core::script_commands::is_deferred()
                && let Some(shape) = crate::overlays::overlay_get_shadow_caster(e)
            {
                return write(&shape);
            }
            let Some(sc) = world.get_component::<ShadowCaster>(e) else {
                set_last_error("entity has no ShadowCaster component");
                return StatusCode::ComponentNotFound;
            };
            write(sc.shape())
        });

        match result {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Replace the polygon vertices of a `ShadowCaster` component.
///
/// If `len == 0` this is equivalent to `acacia_shadow_caster_clear`.
/// The component must already exist on the entity; this does not add it.
/// Refuses non-finite points with `Light2DError::ShapeOutOfRange`.
///
/// # Safety
///
/// `verts` points to `len` readable `FfiVec2` values, or `len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_shadow_caster_set_shape(
    entity: FfiEntity,
    verts: *const FfiVec2,
    len: usize,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_refused();
        // SAFETY: C# passes `verts` as `len` readable vertices.
        let verts = match unsafe { slice(verts, len) } {
            Ok(verts) => verts,
            Err(err) => return report("verts", err),
        };
        let new_shape: Vec<Vector2> = verts.iter().map(|v| Vector2::new(v.x, v.y)).collect();
        set_shape(entity, new_shape)
    })
}

/// Clear (empty) the polygon of a `ShadowCaster` component without removing
/// the component from the entity. An empty shape disables shadow casting.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_shadow_caster_clear(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| set_shape(entity, Vec::new()))
}

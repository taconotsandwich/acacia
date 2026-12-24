use std::mem::MaybeUninit;

use acacia_ffi_abi::{query_out_slice, slice};
use acacia_light2d::ShadowCaster;
use acacia_light2d::engine::apply_set_shadow_caster_shape;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode, report};
use glam::Vec2;

/// Write what fits of `shape` into `out` and return the count written. An
/// empty `out` is a size query and returns the vertex count.
fn write_shape(shape: &[Vec2], out: &mut [MaybeUninit<FfiVec2>]) -> usize {
    if out.is_empty() {
        return shape.len();
    }
    for (slot, vertex) in out.iter_mut().zip(shape) {
        slot.write(FfiVec2 {
            x: vertex.x,
            y: vertex.y,
        });
    }
    shape.len().min(out.len())
}

/// Read the vertices of a `ShadowCaster` component into a caller-provided
/// buffer of `FfiVec2`.
///
/// Returns the number of vertices written into `buf`. If `cap` is smaller
/// than the polygon vertex count, writes as many as fit and returns `cap`; the
/// caller can detect a truncated read because the return value equals `cap`.
/// Returns `usize::MAX` (sentinel) on error (null pointer / dead entity / no
/// world / no component).
///
/// # Safety
///
/// `buf` is null for a size query, or points to `cap` writable `FfiVec2` slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_shadow_caster_get(entity: FfiEntity, buf: *mut FfiVec2, cap: usize) -> usize {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `buf` as `cap` writable vertices, or null to query the count.
        let out = match unsafe { query_out_slice(buf, cap) } {
            Ok(out) => out,
            Err(err) => {
                report("buf", err);
                return usize::MAX;
            }
        };
        let result = with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return usize::MAX;
            }
            if acacia_scripting_core::script_commands::is_deferred()
                && let Some(shape) = crate::overlays::overlay_get_shadow_caster(e)
            {
                return write_shape(&shape, out);
            }
            let Some(sc) = world.get_component::<ShadowCaster>(e) else {
                set_last_error("entity has no ShadowCaster component");
                return usize::MAX;
            };
            write_shape(sc.shape(), out)
        });

        match result {
            Some(n) => n,
            None => {
                set_last_error("no world pointer set");
                usize::MAX
            }
        }
    })
}

/// Replace the polygon vertices of a `ShadowCaster` component.
///
/// If `len == 0` this is equivalent to `acacia_shadow_caster_clear`.
/// The component must already exist on the entity; this does not add it.
///
/// # Safety
///
/// `verts` points to `len` readable `FfiVec2` values, or `len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_shadow_caster_set(entity: FfiEntity, verts: *const FfiVec2, len: usize) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `verts` as `len` readable vertices.
        let verts = match unsafe { slice(verts, len) } {
            Ok(verts) => verts,
            Err(err) => return report("verts", err),
        };
        let new_shape: Vec<Vec2> = verts.iter().map(|v| Vec2::new(v.x, v.y)).collect();

        if acacia_scripting_core::script_commands::is_deferred() {
            let e = acacia_core::Entity::from(entity);
            crate::overlays::overlay_record_shadow_caster(e, new_shape.clone());
            acacia_scripting_ffi::domain_commands::push_domain_command(
                crate::commands::Lighting2dCommand::SetShadowCaster2D {
                    entity: e,
                    shape: new_shape,
                },
            );
            return StatusCode::Ok;
        }

        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            match world.get_component_mut::<ShadowCaster>(e) {
                Some(mut sc) => {
                    apply_set_shadow_caster_shape(&mut sc, new_shape.clone());
                    StatusCode::Ok
                }
                None => {
                    set_last_error("entity has no ShadowCaster component");
                    StatusCode::ComponentNotFound
                }
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Clear (empty) the polygon of a `ShadowCaster` component without removing
/// the component from the entity. An empty shape disables shadow casting.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_shadow_caster_clear(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if acacia_scripting_core::script_commands::is_deferred() {
            let e = acacia_core::Entity::from(entity);
            crate::overlays::overlay_record_shadow_caster(e, Vec::new());
            acacia_scripting_ffi::domain_commands::push_domain_command(
                crate::commands::Lighting2dCommand::SetShadowCaster2D {
                    entity: e,
                    shape: Vec::new(),
                },
            );
            return StatusCode::Ok;
        }

        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            match world.get_component_mut::<ShadowCaster>(e) {
                Some(mut sc) => {
                    apply_set_shadow_caster_shape(&mut sc, Vec::new());
                    StatusCode::Ok
                }
                None => {
                    set_last_error("entity has no ShadowCaster component");
                    StatusCode::ComponentNotFound
                }
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

use acacia_light2d::ShadowCaster2D;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode};
use glam::Vec2;

/// Read the vertices of a `ShadowCaster2D` component into a caller-provided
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
/// `buf` must point to at least `cap` writable `FfiVec2` slots, or be null
/// when `cap == 0` (query-only: caller inspects the return value to size the
/// buffer before a real call).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_shadow_caster2d_get(
    entity: FfiEntity,
    buf: *mut FfiVec2,
    cap: usize,
) -> usize {
    let result = with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return usize::MAX;
        }
        if acacia_scripting_core::script_commands::is_deferred() {
            if let Some(shape) =
                acacia_scripting_core::script_commands::overlay_get_shadow_caster2d(e)
            {
                let count = shape.len();
                if buf.is_null() || cap == 0 {
                    return count;
                }
                let to_write = count.min(cap);
                for (i, vertex) in shape.iter().take(to_write).enumerate() {
                    unsafe {
                        *buf.add(i) = FfiVec2 {
                            x: vertex.x,
                            y: vertex.y,
                        };
                    }
                }
                return to_write;
            }
        }
        let Some(sc) = world.get_component::<ShadowCaster2D>(e) else {
            set_last_error("entity has no ShadowCaster2D component");
            return usize::MAX;
        };
        let verts = &sc.shape;
        let count = verts.len();
        if buf.is_null() || cap == 0 {
            return count;
        }
        let to_write = count.min(cap);
        for (i, vertex) in verts.iter().take(to_write).enumerate() {
            unsafe {
                *buf.add(i) = FfiVec2 {
                    x: vertex.x,
                    y: vertex.y,
                };
            }
        }
        to_write
    });

    match result {
        Some(n) => n,
        None => {
            set_last_error("no world pointer set");
            usize::MAX
        }
    }
}

/// Replace the polygon vertices of a `ShadowCaster2D` component.
///
/// If `len == 0` this is equivalent to `acacia_shadow_caster2d_clear`.
/// The component must already exist on the entity; this does not add it.
///
/// # Safety
///
/// `verts` must point to at least `len` readable `FfiVec2` values, or be null
/// when `len == 0`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_shadow_caster2d_set(
    entity: FfiEntity,
    verts: *const FfiVec2,
    len: usize,
) -> StatusCode {
    if len > 0 && verts.is_null() {
        set_last_error("null vertex pointer with non-zero length");
        return StatusCode::InvalidArgument;
    }

    let new_shape: Vec<Vec2> = if len == 0 {
        Vec::new()
    } else {
        (0..len)
            .map(|i| {
                let v = unsafe { *verts.add(i) };
                Vec2::new(v.x, v.y)
            })
            .collect()
    };

    if acacia_scripting_core::script_commands::is_deferred() {
        let e = acacia_core::Entity::from(entity);
        acacia_scripting_core::script_commands::overlay_record_shadow_caster2d(
            e,
            new_shape.clone(),
        );
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Render2dCommand::SetShadowCaster2D {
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
        match world.get_component_mut::<ShadowCaster2D>(e) {
            Some(sc) => {
                sc.shape = new_shape.clone();
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no ShadowCaster2D component");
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
}

/// Clear (empty) the polygon of a `ShadowCaster2D` component without removing
/// the component from the entity. An empty shape disables shadow casting.
///
/// # Safety
///
/// The world pointer must be set before calling this function.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_shadow_caster2d_clear(entity: FfiEntity) -> StatusCode {
    if acacia_scripting_core::script_commands::is_deferred() {
        let e = acacia_core::Entity::from(entity);
        acacia_scripting_core::script_commands::overlay_record_shadow_caster2d(e, Vec::new());
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Render2dCommand::SetShadowCaster2D {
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
        match world.get_component_mut::<ShadowCaster2D>(e) {
            Some(sc) => {
                sc.shape.clear();
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no ShadowCaster2D component");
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
}

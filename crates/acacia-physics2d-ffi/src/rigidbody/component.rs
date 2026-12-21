use acacia_core::Entity;
use acacia_ffi_abi::{ArgError, In, Out, required};
use acacia_physics2d::resources::PhysicsWorlds2D;
use acacia_physics2d::{Rigidbody2D, WorldId2D, engine};
use acacia_scripting_core::checked_write;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiEntity, StatusCode, report};

use crate::ffi_types::FfiRigidbody2D;
use crate::types::{rigidbody_from_ffi, rigidbody_to_ffi};

const RIGIDBODY_2D_OVERLAY_KEY: &str = "acacia.rigidbody2d.component";
const MISSING_RIGIDBODY_2D: &str = "entity has no Rigidbody2D";

/// Copy the entity's `Rigidbody2D` into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody2d_get(entity: FfiEntity, out: Out<'_, FfiRigidbody2D>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match with_world(|world| {
            let e = Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            match world.get_component::<Rigidbody2D>(e) {
                Some(rb) => {
                    let ffi_rb = if acacia_scripting_core::script_commands::is_deferred() {
                        crate::overlays::overlay_get_rigidbody_2d(e)
                            .or_else(|| {
                                acacia_scripting_core::script_commands::overlay_get_value::<Rigidbody2D>(
                                    e,
                                    RIGIDBODY_2D_OVERLAY_KEY,
                                )
                                .map(rigidbody_to_ffi)
                            })
                            .unwrap_or_else(|| rigidbody_to_ffi(*rb))
                    } else {
                        rigidbody_to_ffi(*rb)
                    };
                    out.write(ffi_rb);
                    StatusCode::Ok
                }
                None => {
                    set_last_error(MISSING_RIGIDBODY_2D);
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

/// Overwrite `entity`'s `Rigidbody2D`, dropping its live body first when the
/// new value moves it to another physics world or changes its body type — the
/// backend rebuilds the body from the new component on the next sync.
fn replace_rigidbody(world: &mut acacia_ecs::World, e: Entity, new_rb: Rigidbody2D) {
    let prev_meta = world
        .get_component::<Rigidbody2D>(e)
        .map(|prev| (WorldId2D(prev.world_id()), prev.body_type()));
    let needs_rebuild = prev_meta
        .map(|(prev_world, prev_body_type)| prev_world.0 != new_rb.world_id() || prev_body_type != new_rb.body_type())
        .unwrap_or(false);
    if needs_rebuild {
        let prev_world = prev_meta.map(|(w, _)| w).unwrap_or_default();
        if let Some(worlds) = world.get_resource_mut::<PhysicsWorlds2D>()
            && let Some(pw) = worlds.get_mut(prev_world)
            && pw.has_body(e)
        {
            pw.remove_body(e);
        }
    }
    world.add_component(e, new_rb);
}

/// Write the entity's `Rigidbody2D`. Adds the component if missing.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody2d_set(entity: FfiEntity, data: In<'_, FfiRigidbody2D>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let data = match required(data) {
            Ok(data) => data,
            Err(err) => return report("data", err),
        };
        let ffi = *data;
        let new_rb = match rigidbody_from_ffi(ffi) {
            Ok(rb) => rb,
            Err(status) => return status,
        };
        let e = Entity::from(entity);
        let existing = with_world(|world| {
            world
                .is_alive(e)
                .then(|| world.get_component::<Rigidbody2D>(e).map(|rb| *rb))
        });
        if let Some(Some(Some(current))) = existing
            && current.world_id() == new_rb.world_id()
            && current.body_type() == new_rb.body_type()
        {
            let status = checked_write::write_component(
                e,
                RIGIDBODY_2D_OVERLAY_KEY,
                MISSING_RIGIDBODY_2D,
                |rb| engine::check_set_rigidbody_2d(rb, new_rb),
                engine::apply_set_rigidbody_2d,
            );
            if status == StatusCode::Ok && acacia_scripting_core::script_commands::is_deferred() {
                crate::overlays::overlay_record_rigidbody_2d(e, ffi);
            }
            return status;
        }
        if acacia_scripting_core::script_commands::is_deferred() {
            crate::overlays::overlay_record_rigidbody_2d(e, ffi);
            acacia_scripting_core::script_commands::push_world_command(move |world| {
                if world.is_alive(e) {
                    replace_rigidbody(world, e, new_rb);
                }
            });
            return StatusCode::Ok;
        }
        match with_world_mut(|world| {
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            replace_rigidbody(world, e, new_rb);
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

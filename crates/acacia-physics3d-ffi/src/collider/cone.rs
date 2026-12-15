use super::*;

/// Copy the entity's `Collider3D::Cone` data into `out`.
/// Returns `ComponentNotFound` if the collider is a different variant.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cone_collider_get(entity: FfiEntity, out: Out<'_, FfiConeCollider>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }

        match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if let Some(kind) = pending_collider_kind(e) {
                if kind == COLLIDER_TYPE_CONE
                    && let Some(data) = script_commands::overlay_get_value(e, COLLIDER_CONE_KEY)
                {
                    out.write(data);
                    return StatusCode::Ok;
                }
                set_last_error("collider is not a Cone");
                return StatusCode::ComponentNotFound;
            }
            match world.get_component::<Collider3D>(e).as_deref() {
                Some(Collider3D::Cone { half_height, radius }) => {
                    out.write(FfiConeCollider {
                        half_height: *half_height,
                        radius: *radius,
                    });
                    StatusCode::Ok
                }
                Some(_) => {
                    set_last_error("collider is not a Cone");
                    StatusCode::ComponentNotFound
                }
                None => {
                    set_last_error("entity has no Collider");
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

/// Replace the entity's `Collider3D` with `Collider3D::Cone`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cone_collider_set(entity: FfiEntity, data: In<'_, FfiConeCollider>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let data = match required(data) {
            Ok(data) => data,
            Err(err) => return report("data", err),
        };

        let ffi = *data;
        if script_commands::is_deferred() {
            return match with_world(|world| {
                let e = acacia_core::Entity::from(entity);
                if !world.is_alive(e) {
                    set_last_error("entity is not alive");
                    return StatusCode::EntityDead;
                }
                defer_collider_kind(e, COLLIDER_TYPE_CONE);
                script_commands::overlay_record_value(e, COLLIDER_CONE_KEY, ffi);
                script_commands::push_world_command(move |world| {
                    if world.is_alive(e) {
                        world.add_component(
                            e,
                            Collider3D::Cone {
                                half_height: ffi.half_height,
                                radius: ffi.radius,
                            },
                        );
                    }
                });
                StatusCode::Ok
            }) {
                Some(status) => status,
                None => {
                    set_last_error("no world pointer set");
                    StatusCode::InternalError
                }
            };
        }

        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let collider = Collider3D::Cone {
                half_height: ffi.half_height,
                radius: ffi.radius,
            };
            world.add_component(e, collider);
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

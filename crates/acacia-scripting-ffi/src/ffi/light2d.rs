use acacia_light2d::{AmbientLight2D, DirectionalLight2D, PointLight2D, ShadowCaster2D};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiEntity, FfiLight2D, FfiLight2DType, FfiVec2, StatusCode};
use glam::Vec2;

fn invalid_light2d<T>(message: &str) -> Result<T, StatusCode> {
    set_last_error(message);
    Err(StatusCode::InvalidArgument)
}

fn require_unit(value: f32, name: &str) -> Result<(), StatusCode> {
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return invalid_light2d(&format!("{name} must be finite and in [0, 1]"));
    }
    Ok(())
}

fn require_non_negative(value: f32, name: &str) -> Result<(), StatusCode> {
    if !value.is_finite() || value < 0.0 {
        return invalid_light2d(&format!("{name} must be finite and non-negative"));
    }
    Ok(())
}

fn require_positive(value: f32, name: &str) -> Result<(), StatusCode> {
    if !value.is_finite() || value <= 0.0 {
        return invalid_light2d(&format!("{name} must be finite and greater than zero"));
    }
    Ok(())
}

fn require_bool_byte(value: u8, name: &str) -> Result<(), StatusCode> {
    if value <= 1 {
        Ok(())
    } else {
        invalid_light2d(&format!("{name} must be 0 or 1"))
    }
}

pub(crate) fn validate_light2d(data: &FfiLight2D) -> Result<(), StatusCode> {
    match data.light_type {
        FfiLight2DType::POINT | FfiLight2DType::DIRECTIONAL | FfiLight2DType::AMBIENT => {}
        _ => return invalid_light2d("invalid Light2DType"),
    }

    require_unit(data.color_r, "2D light color red")?;
    require_unit(data.color_g, "2D light color green")?;
    require_unit(data.color_b, "2D light color blue")?;
    require_non_negative(data.intensity, "2D light intensity")?;
    require_bool_byte(data.enabled, "2D light enabled")?;

    if data.light_type == FfiLight2DType::POINT {
        require_positive(data.radius, "2D point light radius")?;
        require_positive(data.falloff, "2D point light falloff")?;
    }

    if data.light_type == FfiLight2DType::DIRECTIONAL {
        if !data.direction_x.is_finite() || !data.direction_y.is_finite() {
            return invalid_light2d("2D directional light direction must be finite");
        }
        let length_squared =
            data.direction_x * data.direction_x + data.direction_y * data.direction_y;
        if !length_squared.is_finite() || length_squared <= 0.0 {
            return invalid_light2d("2D directional light direction must not be zero");
        }
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// Read helpers
// ---------------------------------------------------------------------------

fn read_light2d(world: &acacia_ecs::World, entity: acacia_core::Entity) -> Option<FfiLight2D> {
    if let Some(pl) = world.get_component::<PointLight2D>(entity) {
        return Some(FfiLight2D {
            light_type: FfiLight2DType::POINT,
            color_r: pl.color.x,
            color_g: pl.color.y,
            color_b: pl.color.z,
            intensity: pl.intensity,
            radius: pl.radius,
            falloff: pl.falloff,
            direction_x: 0.0,
            direction_y: 0.0,
            enabled: if pl.enabled { 1 } else { 0 },
        });
    }
    if let Some(dl) = world.get_component::<DirectionalLight2D>(entity) {
        return Some(FfiLight2D {
            light_type: FfiLight2DType::DIRECTIONAL,
            color_r: dl.color.x,
            color_g: dl.color.y,
            color_b: dl.color.z,
            intensity: dl.intensity,
            radius: 0.0,
            falloff: 0.0,
            direction_x: dl.direction.x,
            direction_y: dl.direction.y,
            enabled: if dl.enabled { 1 } else { 0 },
        });
    }
    if let Some(al) = world.get_component::<AmbientLight2D>(entity) {
        return Some(FfiLight2D {
            light_type: FfiLight2DType::AMBIENT,
            color_r: al.color.x,
            color_g: al.color.y,
            color_b: al.color.z,
            intensity: al.intensity,
            radius: 0.0,
            falloff: 0.0,
            direction_x: 0.0,
            direction_y: 0.0,
            enabled: if al.enabled { 1 } else { 0 },
        });
    }
    None
}

// ---------------------------------------------------------------------------
// Write helper
// ---------------------------------------------------------------------------

pub(crate) fn write_light2d(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    data: &FfiLight2D,
) {
    let color = glam::Vec3::new(data.color_r, data.color_g, data.color_b);

    if data.light_type == FfiLight2DType::POINT {
        world.add_component(
            entity,
            PointLight2D {
                enabled: data.enabled != 0,
                color,
                intensity: data.intensity,
                radius: data.radius,
                falloff: data.falloff,
            },
        );
    } else if data.light_type == FfiLight2DType::DIRECTIONAL {
        world.add_component(
            entity,
            DirectionalLight2D {
                enabled: data.enabled != 0,
                color,
                intensity: data.intensity,
                direction: Vec2::new(data.direction_x, data.direction_y),
            },
        );
    } else if data.light_type == FfiLight2DType::AMBIENT {
        world.add_component(
            entity,
            AmbientLight2D {
                enabled: data.enabled != 0,
                color,
                intensity: data.intensity,
            },
        );
    }
}

// ---------------------------------------------------------------------------
// FfiLight2D get / set
// ---------------------------------------------------------------------------

/// Read whichever 2D light component the entity carries into `*out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiLight2D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_light2d_get(entity: FfiEntity, out: *mut FfiLight2D) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        // Read-through overlay: during deferred dispatch, return this script's own
        // pending whole-light write so it observes its own writes within the same
        // callback (even before the deferred command is flushed to the world).
        if acacia_scripting_core::script_commands::is_deferred() {
            if let Some(light) = acacia_scripting_core::script_commands::overlay_get_light2d(e) {
                unsafe { *out = light };
                return StatusCode::Ok;
            }
        }
        match read_light2d(world, e) {
            Some(light) => {
                unsafe { *out = light };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no 2D light component");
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

/// Write an `FfiLight2D` back to the appropriate ECS component on the entity.
///
/// If the entity is in a deferred-write context the command is buffered and
/// applied at flush time.
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiLight2D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_light2d_set(
    entity: FfiEntity,
    data: *const FfiLight2D,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    let ffi_light = unsafe { *data };
    if let Err(status) = validate_light2d(&ffi_light) {
        return status;
    }

    if acacia_scripting_core::script_commands::is_deferred() {
        let e = acacia_core::Entity::from(entity);
        // Read-your-writes: record this script's pending whole-light write so a
        // later getter in the same callback observes it.
        acacia_scripting_core::script_commands::overlay_record_light2d(e, ffi_light);
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Render2dCommand::SetLight2D {
                entity: e,
                data: ffi_light,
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
        write_light2d(world, e, &ffi_light);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

// ---------------------------------------------------------------------------
// ShadowCaster2D — polygon buffer API
// ---------------------------------------------------------------------------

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
#[no_mangle]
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
        // Read-through overlay: during deferred dispatch, serve this script's own
        // pending polygon so it observes its own writes within the same callback.
        if acacia_scripting_core::script_commands::is_deferred() {
            if let Some(shape) =
                acacia_scripting_core::script_commands::overlay_get_shadow_caster2d(e)
            {
                let count = shape.len();
                if buf.is_null() || cap == 0 {
                    return count;
                }
                let to_write = count.min(cap);
                for i in 0..to_write {
                    unsafe {
                        *buf.add(i) = FfiVec2 {
                            x: shape[i].x,
                            y: shape[i].y,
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
        for i in 0..to_write {
            unsafe {
                *buf.add(i) = FfiVec2 {
                    x: verts[i].x,
                    y: verts[i].y,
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
#[no_mangle]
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
        // Read-your-writes: record this script's pending polygon so a later getter
        // in the same callback observes it.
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
#[no_mangle]
pub unsafe extern "C" fn acacia_shadow_caster2d_clear(entity: FfiEntity) -> StatusCode {
    if acacia_scripting_core::script_commands::is_deferred() {
        let e = acacia_core::Entity::from(entity);
        // Read-your-writes: record the emptied polygon so a later getter in the
        // same callback observes the clear.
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

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use acacia_ecs::world::World;

    use super::*;
    use acacia_scripting_core::ffi::entity::acacia_entity_create;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<PointLight2D>("PointLight2D");
        world.register_component::<DirectionalLight2D>("DirectionalLight2D");
        world.register_component::<AmbientLight2D>("AmbientLight2D");
        world.register_component::<ShadowCaster2D>("ShadowCaster2D");
        world
    }

    // --- PointLight2D ---

    #[test]
    fn point_light2d_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();

        let light = FfiLight2D {
            light_type: FfiLight2DType::POINT,
            color_r: 1.0,
            color_g: 0.5,
            color_b: 0.0,
            intensity: 4.0,
            radius: 10.0,
            falloff: 2.0,
            direction_x: 0.0,
            direction_y: 0.0,
            enabled: 0,
        };
        let status = unsafe { acacia_light2d_set(entity, &light as *const FfiLight2D) };
        assert_eq!(status, StatusCode::Ok);

        let mut out = FfiLight2D {
            light_type: FfiLight2DType::AMBIENT,
            color_r: 0.0,
            color_g: 0.0,
            color_b: 0.0,
            intensity: 0.0,
            radius: 0.0,
            falloff: 0.0,
            direction_x: 0.0,
            direction_y: 0.0,
            enabled: 0,
        };
        let status = unsafe { acacia_light2d_get(entity, &mut out as *mut FfiLight2D) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.light_type, FfiLight2DType::POINT);
        assert_eq!(out.color_r, 1.0);
        assert_eq!(out.intensity, 4.0);
        assert_eq!(out.radius, 10.0);
        assert_eq!(out.falloff, 2.0);
        assert_eq!(out.enabled, 0);

        clear_world_ptr();
    }

    // --- DirectionalLight2D ---

    #[test]
    fn directional_light2d_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();

        let light = FfiLight2D {
            light_type: FfiLight2DType::DIRECTIONAL,
            color_r: 0.9,
            color_g: 0.9,
            color_b: 1.0,
            intensity: 2.0,
            radius: 0.0,
            falloff: 0.0,
            direction_x: 0.0,
            direction_y: -1.0,
            enabled: 0,
        };
        let status = unsafe { acacia_light2d_set(entity, &light as *const FfiLight2D) };
        assert_eq!(status, StatusCode::Ok);

        let mut out = FfiLight2D {
            light_type: FfiLight2DType::AMBIENT,
            color_r: 0.0,
            color_g: 0.0,
            color_b: 0.0,
            intensity: 0.0,
            radius: 0.0,
            falloff: 0.0,
            direction_x: 0.0,
            direction_y: 0.0,
            enabled: 0,
        };
        let status = unsafe { acacia_light2d_get(entity, &mut out as *mut FfiLight2D) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.light_type, FfiLight2DType::DIRECTIONAL);
        assert_eq!(out.direction_x, 0.0);
        assert_eq!(out.direction_y, -1.0);
        assert_eq!(out.intensity, 2.0);
        assert_eq!(out.enabled, 0);

        clear_world_ptr();
    }

    // --- AmbientLight2D ---

    #[test]
    fn ambient_light2d_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();

        let light = FfiLight2D {
            light_type: FfiLight2DType::AMBIENT,
            color_r: 0.1,
            color_g: 0.1,
            color_b: 0.15,
            intensity: 0.3,
            radius: 0.0,
            falloff: 0.0,
            direction_x: 0.0,
            direction_y: 0.0,
            enabled: 0,
        };
        let status = unsafe { acacia_light2d_set(entity, &light as *const FfiLight2D) };
        assert_eq!(status, StatusCode::Ok);

        let mut out = FfiLight2D {
            light_type: FfiLight2DType::POINT,
            color_r: 0.0,
            color_g: 0.0,
            color_b: 0.0,
            intensity: 0.0,
            radius: 0.0,
            falloff: 0.0,
            direction_x: 0.0,
            direction_y: 0.0,
            enabled: 0,
        };
        let status = unsafe { acacia_light2d_get(entity, &mut out as *mut FfiLight2D) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.light_type, FfiLight2DType::AMBIENT);
        assert_eq!(out.color_b, 0.15);
        assert_eq!(out.intensity, 0.3);
        assert_eq!(out.enabled, 0);

        clear_world_ptr();
    }

    #[test]
    fn light2d_set_rejects_invalid_ffi_values() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let mut light = FfiLight2D {
            light_type: FfiLight2DType::POINT,
            color_r: 1.0,
            color_g: 0.5,
            color_b: 0.0,
            intensity: 4.0,
            radius: 10.0,
            falloff: 2.0,
            direction_x: 0.0,
            direction_y: 0.0,
            enabled: 1,
        };

        light.light_type = FfiLight2DType(255);
        assert_eq!(
            unsafe { acacia_light2d_set(entity, &light as *const FfiLight2D) },
            StatusCode::InvalidArgument
        );

        light.light_type = FfiLight2DType::POINT;
        light.enabled = 2;
        assert_eq!(
            unsafe { acacia_light2d_set(entity, &light as *const FfiLight2D) },
            StatusCode::InvalidArgument
        );

        light.enabled = 1;
        light.color_g = 2.0;
        assert_eq!(
            unsafe { acacia_light2d_set(entity, &light as *const FfiLight2D) },
            StatusCode::InvalidArgument
        );

        light.color_g = 0.5;
        light.intensity = -1.0;
        assert_eq!(
            unsafe { acacia_light2d_set(entity, &light as *const FfiLight2D) },
            StatusCode::InvalidArgument
        );

        light.intensity = 4.0;
        light.radius = 0.0;
        assert_eq!(
            unsafe { acacia_light2d_set(entity, &light as *const FfiLight2D) },
            StatusCode::InvalidArgument
        );

        light.radius = 10.0;
        light.falloff = f32::NAN;
        assert_eq!(
            unsafe { acacia_light2d_set(entity, &light as *const FfiLight2D) },
            StatusCode::InvalidArgument
        );

        light.light_type = FfiLight2DType::DIRECTIONAL;
        light.falloff = 2.0;
        light.direction_x = 0.0;
        light.direction_y = 0.0;
        assert_eq!(
            unsafe { acacia_light2d_set(entity, &light as *const FfiLight2D) },
            StatusCode::InvalidArgument
        );

        light.direction_y = f32::INFINITY;
        assert_eq!(
            unsafe { acacia_light2d_set(entity, &light as *const FfiLight2D) },
            StatusCode::InvalidArgument
        );

        clear_world_ptr();
    }

    // --- Error paths ---

    #[test]
    fn light2d_get_null_ptr() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_light2d_get(entity, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn light2d_get_dead_entity() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let mut out = FfiLight2D {
            light_type: FfiLight2DType::AMBIENT,
            color_r: 0.0,
            color_g: 0.0,
            color_b: 0.0,
            intensity: 0.0,
            radius: 0.0,
            falloff: 0.0,
            direction_x: 0.0,
            direction_y: 0.0,
            enabled: 0,
        };
        let status = unsafe { acacia_light2d_get(entity, &mut out as *mut FfiLight2D) };
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn light2d_get_no_component() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let mut out = FfiLight2D {
            light_type: FfiLight2DType::AMBIENT,
            color_r: 0.0,
            color_g: 0.0,
            color_b: 0.0,
            intensity: 0.0,
            radius: 0.0,
            falloff: 0.0,
            direction_x: 0.0,
            direction_y: 0.0,
            enabled: 0,
        };
        let status = unsafe { acacia_light2d_get(entity, &mut out as *mut FfiLight2D) };
        assert_eq!(status, StatusCode::ComponentNotFound);

        clear_world_ptr();
    }

    #[test]
    fn light2d_get_no_world() {
        clear_world_ptr();
        let mut out = FfiLight2D {
            light_type: FfiLight2DType::AMBIENT,
            color_r: 0.0,
            color_g: 0.0,
            color_b: 0.0,
            intensity: 0.0,
            radius: 0.0,
            falloff: 0.0,
            direction_x: 0.0,
            direction_y: 0.0,
            enabled: 0,
        };
        let status = unsafe { acacia_light2d_get(FfiEntity(1), &mut out as *mut FfiLight2D) };
        assert_eq!(status, StatusCode::InternalError);
    }

    // --- ShadowCaster2D ---

    #[test]
    fn shadow_caster2d_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        world.add_component(
            acacia_core::Entity::from(entity),
            ShadowCaster2D { shape: Vec::new() },
        );

        let verts = [
            FfiVec2 { x: 0.0, y: 0.0 },
            FfiVec2 { x: 1.0, y: 0.0 },
            FfiVec2 { x: 0.5, y: 1.0 },
        ];
        let status = unsafe { acacia_shadow_caster2d_set(entity, verts.as_ptr(), verts.len()) };
        assert_eq!(status, StatusCode::Ok);

        let mut out = [FfiVec2 { x: 0.0, y: 0.0 }; 8];
        let count = unsafe { acacia_shadow_caster2d_get(entity, out.as_mut_ptr(), out.len()) };
        assert_eq!(count, 3);
        assert_eq!(out[0].x, 0.0);
        assert_eq!(out[1].x, 1.0);
        assert_eq!(out[2].x, 0.5);
        assert_eq!(out[2].y, 1.0);

        clear_world_ptr();
    }

    #[test]
    fn shadow_caster2d_clear() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        world.add_component(
            acacia_core::Entity::from(entity),
            ShadowCaster2D {
                shape: vec![Vec2::ZERO, Vec2::ONE],
            },
        );

        let status = unsafe { acacia_shadow_caster2d_clear(entity) };
        assert_eq!(status, StatusCode::Ok);

        let count = unsafe { acacia_shadow_caster2d_get(entity, std::ptr::null_mut(), 0) };
        assert_eq!(count, 0);

        clear_world_ptr();
    }

    #[test]
    fn shadow_caster2d_get_query_only_cap_zero() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        world.add_component(
            acacia_core::Entity::from(entity),
            ShadowCaster2D {
                shape: vec![Vec2::ZERO; 5],
            },
        );

        let count = unsafe { acacia_shadow_caster2d_get(entity, std::ptr::null_mut(), 0) };
        assert_eq!(count, 5);

        clear_world_ptr();
    }
}

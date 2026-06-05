use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::{FfiEntity, FfiVec3};

use acacia_physics::{Collider, ColliderProps, CombineMode, PhysicsMaterial};

pub const COLLIDER_TYPE_SPHERE: u8 = 0;
pub const COLLIDER_TYPE_BOX: u8 = 1;
pub const COLLIDER_TYPE_CAPSULE: u8 = 2;
pub const COLLIDER_TYPE_CYLINDER: u8 = 3;
pub const COLLIDER_TYPE_CONE: u8 = 4;
pub const COLLIDER_TYPE_CONVEX_HULL: u8 = 5;
pub const COLLIDER_TYPE_TRIMESH: u8 = 6;
pub const COLLIDER_TYPE_HEIGHTFIELD: u8 = 7;

const COLLIDER_KIND_KEY: &str = "acacia.collider3d.kind";
const COLLIDER_PROPS_KEY: &str = "acacia.collider3d.props";
const COLLIDER_BOX_KEY: &str = "acacia.collider3d.box";
const COLLIDER_SPHERE_KEY: &str = "acacia.collider3d.sphere";
const COLLIDER_CAPSULE_KEY: &str = "acacia.collider3d.capsule";
const COLLIDER_CYLINDER_KEY: &str = "acacia.collider3d.cylinder";
const COLLIDER_CONE_KEY: &str = "acacia.collider3d.cone";

/// FFI-safe collider properties (flattened PhysicsMaterial into top-level fields).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiColliderProps {
    pub offset: FfiVec3,
    pub friction: f32,
    pub restitution: f32,
    pub density: f32,
    pub contact_skin: f32,
    pub is_trigger: u8,
    pub friction_combine: u8,
    pub restitution_combine: u8,
}

/// FFI-safe box collider shape data.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiBoxCollider {
    pub half_extents: FfiVec3,
}

/// FFI-safe sphere collider shape data.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiSphereCollider {
    pub radius: f32,
}

/// FFI-safe capsule collider shape data.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiCapsuleCollider {
    pub half_height: f32,
    pub radius: f32,
}

/// FFI-safe cylinder collider shape data.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiCylinderCollider {
    pub half_height: f32,
    pub radius: f32,
}

/// FFI-safe cone collider shape data.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiConeCollider {
    pub half_height: f32,
    pub radius: f32,
}

fn combine_mode_to_u8(mode: CombineMode) -> u8 {
    match mode {
        CombineMode::Average => 0,
        CombineMode::Minimum => 1,
        CombineMode::Maximum => 2,
        CombineMode::Multiply => 3,
    }
}

fn invalid_collider<T>(message: &str) -> Result<T, StatusCode> {
    set_last_error(message);
    Err(StatusCode::InvalidArgument)
}

fn require_finite(value: f32, name: &str) -> Result<f32, StatusCode> {
    if !value.is_finite() {
        return invalid_collider(&format!("{name} must be finite"));
    }
    Ok(value)
}

fn require_non_negative(value: f32, name: &str) -> Result<f32, StatusCode> {
    if !value.is_finite() || value < 0.0 {
        return invalid_collider(&format!("{name} must be finite and non-negative"));
    }
    Ok(value)
}

fn require_positive(value: f32, name: &str) -> Result<f32, StatusCode> {
    if !value.is_finite() || value <= 0.0 {
        return invalid_collider(&format!("{name} must be finite and greater than zero"));
    }
    Ok(value)
}

fn u8_to_combine_mode(v: u8) -> Result<CombineMode, StatusCode> {
    match v {
        0 => Ok(CombineMode::Average),
        1 => Ok(CombineMode::Minimum),
        2 => Ok(CombineMode::Maximum),
        3 => Ok(CombineMode::Multiply),
        _ => invalid_collider("invalid collider material combine mode"),
    }
}

impl From<ColliderProps> for FfiColliderProps {
    fn from(props: ColliderProps) -> Self {
        FfiColliderProps {
            offset: FfiVec3 {
                x: props.offset.x,
                y: props.offset.y,
                z: props.offset.z,
            },
            friction: props.material.friction,
            restitution: props.material.restitution,
            density: props.density,
            contact_skin: props.contact_skin,
            is_trigger: if props.is_trigger { 1 } else { 0 },
            friction_combine: combine_mode_to_u8(props.material.friction_combine),
            restitution_combine: combine_mode_to_u8(props.material.restitution_combine),
        }
    }
}

fn collider_props_from_ffi(ffi: FfiColliderProps) -> Result<ColliderProps, StatusCode> {
    Ok(ColliderProps {
        offset: glam::Vec3::new(
            require_finite(ffi.offset.x, "collider offset x")?,
            require_finite(ffi.offset.y, "collider offset y")?,
            require_finite(ffi.offset.z, "collider offset z")?,
        ),
        is_trigger: ffi.is_trigger != 0,
        material: PhysicsMaterial {
            friction: require_non_negative(ffi.friction, "collider friction")?,
            restitution: require_non_negative(ffi.restitution, "collider restitution")?,
            friction_combine: u8_to_combine_mode(ffi.friction_combine)?,
            restitution_combine: u8_to_combine_mode(ffi.restitution_combine)?,
        },
        density: require_positive(ffi.density, "collider density")?,
        contact_skin: require_non_negative(ffi.contact_skin, "collider contact skin")?,
    })
}

fn pending_collider_kind(entity: acacia_core::Entity) -> Option<u8> {
    script_commands::overlay_get_value(entity, COLLIDER_KIND_KEY)
}

fn defer_collider_kind(entity: acacia_core::Entity, kind: u8) {
    script_commands::overlay_record_value(entity, COLLIDER_KIND_KEY, kind);
}

/// Copy the entity's `ColliderProps` into `out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiColliderProps`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_collider_props_get(
    entity: FfiEntity,
    out: *mut FfiColliderProps,
) -> StatusCode {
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
        if let Some(props) = script_commands::overlay_get_value(e, COLLIDER_PROPS_KEY) {
            unsafe { *out = props };
            return StatusCode::Ok;
        }
        match world.get_component::<ColliderProps>(e) {
            Some(props) => {
                unsafe { *out = FfiColliderProps::from(props.clone()) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no ColliderProps");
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

/// Overwrite the entity's `ColliderProps` with the value at `data`.
/// If the entity does not have `ColliderProps`, one is added.
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiColliderProps`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_collider_props_set(
    entity: FfiEntity,
    data: *const FfiColliderProps,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    let ffi_props = unsafe { *data };
    let props = match collider_props_from_ffi(ffi_props) {
        Ok(props) => props,
        Err(status) => return status,
    };
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            script_commands::overlay_record_value(e, COLLIDER_PROPS_KEY, ffi_props);
            script_commands::push_world_command(move |world| {
                if world.is_alive(e) {
                    world.add_component(e, props.clone());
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
        world.add_component(e, props);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Write the discriminant of the entity's `Collider` enum variant to `out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `u8`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_collider_get_type(entity: FfiEntity, out: *mut u8) -> StatusCode {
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
        if let Some(kind) = pending_collider_kind(e) {
            unsafe { *out = kind };
            return StatusCode::Ok;
        }
        match world.get_component::<Collider>(e) {
            Some(collider) => {
                let disc = match collider {
                    Collider::Sphere { .. } => COLLIDER_TYPE_SPHERE,
                    Collider::Box { .. } => COLLIDER_TYPE_BOX,
                    Collider::Capsule { .. } => COLLIDER_TYPE_CAPSULE,
                    Collider::Cylinder { .. } => COLLIDER_TYPE_CYLINDER,
                    Collider::Cone { .. } => COLLIDER_TYPE_CONE,
                    Collider::ConvexHull { .. } => COLLIDER_TYPE_CONVEX_HULL,
                    Collider::TriMesh { .. } => COLLIDER_TYPE_TRIMESH,
                    Collider::Heightfield { .. } => COLLIDER_TYPE_HEIGHTFIELD,
                };
                unsafe { *out = disc };
                StatusCode::Ok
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
}

/// Copy the entity's `Collider::Box` data into `out`.
/// Returns `ComponentNotFound` if the collider is a different variant.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiBoxCollider`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_box_collider_get(
    entity: FfiEntity,
    out: *mut FfiBoxCollider,
) -> StatusCode {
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
        if let Some(kind) = pending_collider_kind(e) {
            if kind == COLLIDER_TYPE_BOX {
                if let Some(data) = script_commands::overlay_get_value(e, COLLIDER_BOX_KEY) {
                    unsafe { *out = data };
                    return StatusCode::Ok;
                }
            }
            set_last_error("collider is not a Box");
            return StatusCode::ComponentNotFound;
        }
        match world.get_component::<Collider>(e) {
            Some(Collider::Box { half_extents }) => {
                unsafe {
                    *out = FfiBoxCollider {
                        half_extents: FfiVec3 {
                            x: half_extents.x,
                            y: half_extents.y,
                            z: half_extents.z,
                        },
                    }
                };
                StatusCode::Ok
            }
            Some(_) => {
                set_last_error("collider is not a Box");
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
}

/// Replace the entity's `Collider` with `Collider::Box`.
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiBoxCollider`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_box_collider_set(
    entity: FfiEntity,
    data: *const FfiBoxCollider,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    let ffi = unsafe { *data };
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            defer_collider_kind(e, COLLIDER_TYPE_BOX);
            script_commands::overlay_record_value(e, COLLIDER_BOX_KEY, ffi);
            script_commands::push_world_command(move |world| {
                if world.is_alive(e) {
                    world.add_component(
                        e,
                        Collider::Box {
                            half_extents: glam::Vec3::new(
                                ffi.half_extents.x,
                                ffi.half_extents.y,
                                ffi.half_extents.z,
                            ),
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
        let collider = Collider::Box {
            half_extents: glam::Vec3::new(
                ffi.half_extents.x,
                ffi.half_extents.y,
                ffi.half_extents.z,
            ),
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
}

/// Copy the entity's `Collider::Sphere` data into `out`.
/// Returns `ComponentNotFound` if the collider is a different variant.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiSphereCollider`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_sphere_collider_get(
    entity: FfiEntity,
    out: *mut FfiSphereCollider,
) -> StatusCode {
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
        if let Some(kind) = pending_collider_kind(e) {
            if kind == COLLIDER_TYPE_SPHERE {
                if let Some(data) = script_commands::overlay_get_value(e, COLLIDER_SPHERE_KEY) {
                    unsafe { *out = data };
                    return StatusCode::Ok;
                }
            }
            set_last_error("collider is not a Sphere");
            return StatusCode::ComponentNotFound;
        }
        match world.get_component::<Collider>(e) {
            Some(Collider::Sphere { radius }) => {
                unsafe { *out = FfiSphereCollider { radius: *radius } };
                StatusCode::Ok
            }
            Some(_) => {
                set_last_error("collider is not a Sphere");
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
}

/// Replace the entity's `Collider` with `Collider::Sphere`.
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiSphereCollider`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_sphere_collider_set(
    entity: FfiEntity,
    data: *const FfiSphereCollider,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    let ffi = unsafe { *data };
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            defer_collider_kind(e, COLLIDER_TYPE_SPHERE);
            script_commands::overlay_record_value(e, COLLIDER_SPHERE_KEY, ffi);
            script_commands::push_world_command(move |world| {
                if world.is_alive(e) {
                    world.add_component(e, Collider::Sphere { radius: ffi.radius });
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
        let collider = Collider::Sphere { radius: ffi.radius };
        world.add_component(e, collider);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Copy the entity's `Collider::Capsule` data into `out`.
/// Returns `ComponentNotFound` if the collider is a different variant.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiCapsuleCollider`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_capsule_collider_get(
    entity: FfiEntity,
    out: *mut FfiCapsuleCollider,
) -> StatusCode {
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
        if let Some(kind) = pending_collider_kind(e) {
            if kind == COLLIDER_TYPE_CAPSULE {
                if let Some(data) = script_commands::overlay_get_value(e, COLLIDER_CAPSULE_KEY) {
                    unsafe { *out = data };
                    return StatusCode::Ok;
                }
            }
            set_last_error("collider is not a Capsule");
            return StatusCode::ComponentNotFound;
        }
        match world.get_component::<Collider>(e) {
            Some(Collider::Capsule {
                half_height,
                radius,
            }) => {
                unsafe {
                    *out = FfiCapsuleCollider {
                        half_height: *half_height,
                        radius: *radius,
                    }
                };
                StatusCode::Ok
            }
            Some(_) => {
                set_last_error("collider is not a Capsule");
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
}

/// Replace the entity's `Collider` with `Collider::Capsule`.
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiCapsuleCollider`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_capsule_collider_set(
    entity: FfiEntity,
    data: *const FfiCapsuleCollider,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    let ffi = unsafe { *data };
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            defer_collider_kind(e, COLLIDER_TYPE_CAPSULE);
            script_commands::overlay_record_value(e, COLLIDER_CAPSULE_KEY, ffi);
            script_commands::push_world_command(move |world| {
                if world.is_alive(e) {
                    world.add_component(
                        e,
                        Collider::Capsule {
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
        let collider = Collider::Capsule {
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
}

/// Copy the entity's `Collider::Cylinder` data into `out`.
/// Returns `ComponentNotFound` if the collider is a different variant.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiCylinderCollider`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_cylinder_collider_get(
    entity: FfiEntity,
    out: *mut FfiCylinderCollider,
) -> StatusCode {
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
        if let Some(kind) = pending_collider_kind(e) {
            if kind == COLLIDER_TYPE_CYLINDER {
                if let Some(data) = script_commands::overlay_get_value(e, COLLIDER_CYLINDER_KEY) {
                    unsafe { *out = data };
                    return StatusCode::Ok;
                }
            }
            set_last_error("collider is not a Cylinder");
            return StatusCode::ComponentNotFound;
        }
        match world.get_component::<Collider>(e) {
            Some(Collider::Cylinder {
                half_height,
                radius,
            }) => {
                unsafe {
                    *out = FfiCylinderCollider {
                        half_height: *half_height,
                        radius: *radius,
                    }
                };
                StatusCode::Ok
            }
            Some(_) => {
                set_last_error("collider is not a Cylinder");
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
}

/// Replace the entity's `Collider` with `Collider::Cylinder`.
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiCylinderCollider`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_cylinder_collider_set(
    entity: FfiEntity,
    data: *const FfiCylinderCollider,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    let ffi = unsafe { *data };
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            defer_collider_kind(e, COLLIDER_TYPE_CYLINDER);
            script_commands::overlay_record_value(e, COLLIDER_CYLINDER_KEY, ffi);
            script_commands::push_world_command(move |world| {
                if world.is_alive(e) {
                    world.add_component(
                        e,
                        Collider::Cylinder {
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
        let collider = Collider::Cylinder {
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
}

/// Copy the entity's `Collider::Cone` data into `out`.
/// Returns `ComponentNotFound` if the collider is a different variant.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiConeCollider`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_cone_collider_get(
    entity: FfiEntity,
    out: *mut FfiConeCollider,
) -> StatusCode {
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
        if let Some(kind) = pending_collider_kind(e) {
            if kind == COLLIDER_TYPE_CONE {
                if let Some(data) = script_commands::overlay_get_value(e, COLLIDER_CONE_KEY) {
                    unsafe { *out = data };
                    return StatusCode::Ok;
                }
            }
            set_last_error("collider is not a Cone");
            return StatusCode::ComponentNotFound;
        }
        match world.get_component::<Collider>(e) {
            Some(Collider::Cone {
                half_height,
                radius,
            }) => {
                unsafe {
                    *out = FfiConeCollider {
                        half_height: *half_height,
                        radius: *radius,
                    }
                };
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
}

/// Replace the entity's `Collider` with `Collider::Cone`.
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiConeCollider`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_cone_collider_set(
    entity: FfiEntity,
    data: *const FfiConeCollider,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    let ffi = unsafe { *data };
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
                        Collider::Cone {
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
        let collider = Collider::Cone {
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
}

/// Replace the entity's `Collider` with `Collider::TriMesh`.
///
/// # Safety
///
/// `vertices_ptr` must point to `vertex_count * 3` readable `f32` values (3 floats per vertex).
/// `indices_ptr` must point to `triangle_count * 3` readable `u32` values (3 indices per triangle).
/// Neither pointer may be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_trimesh_collider_set(
    entity: FfiEntity,
    vertices_ptr: *const f32,
    vertex_count: i32,
    indices_ptr: *const u32,
    triangle_count: i32,
) -> StatusCode {
    if vertices_ptr.is_null() || indices_ptr.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    if vertex_count < 0 || triangle_count < 0 {
        set_last_error("negative count");
        return StatusCode::InvalidArgument;
    }

    let vcount = vertex_count as usize;
    let tcount = triangle_count as usize;

    let raw_floats = unsafe { std::slice::from_raw_parts(vertices_ptr, vcount * 3) };
    let vertices: Vec<glam::Vec3> = raw_floats
        .chunks_exact(3)
        .map(|c| glam::Vec3::new(c[0], c[1], c[2]))
        .collect();

    let raw_indices = unsafe { std::slice::from_raw_parts(indices_ptr, tcount * 3) };
    let indices: Vec<[u32; 3]> = raw_indices
        .chunks_exact(3)
        .map(|c| [c[0], c[1], c[2]])
        .collect();

    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            defer_collider_kind(e, COLLIDER_TYPE_TRIMESH);
            script_commands::push_world_command(move |world| {
                if world.is_alive(e) {
                    world.add_component(e, Collider::TriMesh { vertices, indices });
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
        let collider = Collider::TriMesh { vertices, indices };
        world.add_component(e, collider);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Replace the entity's `Collider` with `Collider::Heightfield`.
///
/// # Safety
///
/// `heights_ptr` must point to `rows * cols` readable `f32` values in row-major order.
/// Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_heightfield_collider_set(
    entity: FfiEntity,
    heights_ptr: *const f32,
    rows: i32,
    cols: i32,
    scale_x: f32,
    scale_y: f32,
    scale_z: f32,
) -> StatusCode {
    if heights_ptr.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    if rows < 0 || cols < 0 {
        set_last_error("negative dimension");
        return StatusCode::InvalidArgument;
    }

    let nrows = rows as usize;
    let ncols = cols as usize;
    let total = nrows * ncols;

    let raw = unsafe { std::slice::from_raw_parts(heights_ptr, total) };
    let heights: Vec<Vec<f32>> = raw.chunks_exact(ncols).map(|row| row.to_vec()).collect();
    let scale = glam::Vec3::new(scale_x, scale_y, scale_z);

    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            defer_collider_kind(e, COLLIDER_TYPE_HEIGHTFIELD);
            script_commands::push_world_command(move |world| {
                if world.is_alive(e) {
                    world.add_component(e, Collider::Heightfield { heights, scale });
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
        let collider = Collider::Heightfield { heights, scale };
        world.add_component(e, collider);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[cfg(test)]
mod tests {
    use acacia_ecs::world::World;

    use super::*;
    use acacia_scripting_core::ffi::entity::acacia_entity_create;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use acacia_scripting_core::script_commands::{
        begin_script_overlay, clear_world_commands, end_script_overlay, enter_deferred,
        exit_deferred, flush_world_commands, take_commands,
    };

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<Collider>("Collider3D");
        world.register_component::<ColliderProps>("ColliderProps");
        world
    }

    fn reset_dispatch_state() {
        exit_deferred();
        end_script_overlay();
        let _ = take_commands();
        clear_world_commands();
    }

    #[test]
    fn collider_props_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();

        let props = FfiColliderProps {
            offset: FfiVec3 {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            },
            friction: 0.3,
            restitution: 0.8,
            density: 5.0,
            contact_skin: 0.01,
            is_trigger: 1,
            friction_combine: 2,
            restitution_combine: 3,
        };

        let status =
            unsafe { acacia_collider_props_set(entity, &props as *const FfiColliderProps) };
        assert_eq!(status, StatusCode::Ok);

        let mut out = FfiColliderProps {
            offset: FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            friction: 0.0,
            restitution: 0.0,
            density: 0.0,
            contact_skin: 0.0,
            is_trigger: 0,
            friction_combine: 0,
            restitution_combine: 0,
        };
        let status =
            unsafe { acacia_collider_props_get(entity, &mut out as *mut FfiColliderProps) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.offset.x, 1.0);
        assert_eq!(out.offset.y, 2.0);
        assert_eq!(out.offset.z, 3.0);
        assert_eq!(out.is_trigger, 1);
        assert_eq!(out.friction, 0.3);
        assert_eq!(out.restitution, 0.8);
        assert_eq!(out.friction_combine, 2);
        assert_eq!(out.restitution_combine, 3);
        assert_eq!(out.density, 5.0);
        assert_eq!(out.contact_skin, 0.01);

        clear_world_ptr();
    }

    #[test]
    fn collider_props_reject_invalid_ffi_values() {
        clear_world_ptr();
        let entity = FfiEntity(1);
        let mut props = FfiColliderProps {
            offset: FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            friction: 0.3,
            restitution: 0.8,
            density: 5.0,
            contact_skin: 0.01,
            is_trigger: 0,
            friction_combine: 0,
            restitution_combine: 0,
        };

        props.friction_combine = 255;
        assert_eq!(
            unsafe { acacia_collider_props_set(entity, &props as *const FfiColliderProps) },
            StatusCode::InvalidArgument
        );

        props.friction_combine = 0;
        props.restitution_combine = 255;
        assert_eq!(
            unsafe { acacia_collider_props_set(entity, &props as *const FfiColliderProps) },
            StatusCode::InvalidArgument
        );

        props.restitution_combine = 0;
        props.density = 0.0;
        assert_eq!(
            unsafe { acacia_collider_props_set(entity, &props as *const FfiColliderProps) },
            StatusCode::InvalidArgument
        );
    }

    #[test]
    fn box_collider_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();

        let data = FfiBoxCollider {
            half_extents: FfiVec3 {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            },
        };

        let status = unsafe { acacia_box_collider_set(entity, &data as *const FfiBoxCollider) };
        assert_eq!(status, StatusCode::Ok);

        let mut out = FfiBoxCollider {
            half_extents: FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
        };
        let status = unsafe { acacia_box_collider_get(entity, &mut out as *mut FfiBoxCollider) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out.half_extents.x, 1.0);
        assert_eq!(out.half_extents.y, 2.0);
        assert_eq!(out.half_extents.z, 3.0);

        clear_world_ptr();
    }

    #[test]
    fn deferred_box_collider_reads_through_and_flushes() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        world.add_component(e, Collider::Sphere { radius: 1.0 });

        enter_deferred();
        begin_script_overlay();

        let data = FfiBoxCollider {
            half_extents: FfiVec3 {
                x: 2.0,
                y: 3.0,
                z: 4.0,
            },
        };
        let status = unsafe { acacia_box_collider_set(entity, &data as *const FfiBoxCollider) };
        assert_eq!(status, StatusCode::Ok);

        let mut kind = 0;
        assert_eq!(
            unsafe { acacia_collider_get_type(entity, &mut kind as *mut u8) },
            StatusCode::Ok
        );
        assert_eq!(kind, COLLIDER_TYPE_BOX);

        let mut out = FfiBoxCollider {
            half_extents: FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
        };
        assert_eq!(
            unsafe { acacia_box_collider_get(entity, &mut out as *mut FfiBoxCollider) },
            StatusCode::Ok
        );
        assert_eq!(out.half_extents.x, 2.0);

        assert!(
            matches!(
                world.get_component::<Collider>(e),
                Some(Collider::Sphere { .. })
            ),
            "deferred collider write must not touch the live world before flush"
        );

        end_script_overlay();
        exit_deferred();
        flush_world_commands(&mut world);

        match world.get_component::<Collider>(e) {
            Some(Collider::Box { half_extents }) => assert_eq!(half_extents.x, 2.0),
            other => panic!("expected flushed box collider, got {other:?}"),
        }

        reset_dispatch_state();
        clear_world_ptr();
    }

    #[test]
    fn collider_get_type_returns_correct_discriminant() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();

        let data = FfiSphereCollider { radius: 1.0 };
        let status =
            unsafe { acacia_sphere_collider_set(entity, &data as *const FfiSphereCollider) };
        assert_eq!(status, StatusCode::Ok);

        let mut disc: u8 = 255;
        let status = unsafe { acacia_collider_get_type(entity, &mut disc as *mut u8) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(disc, COLLIDER_TYPE_SPHERE);

        clear_world_ptr();
    }

    #[test]
    fn wrong_variant_returns_component_not_found() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();

        let sphere = FfiSphereCollider { radius: 1.0 };
        let status =
            unsafe { acacia_sphere_collider_set(entity, &sphere as *const FfiSphereCollider) };
        assert_eq!(status, StatusCode::Ok);

        let mut out = FfiBoxCollider {
            half_extents: FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
        };
        let status = unsafe { acacia_box_collider_get(entity, &mut out as *mut FfiBoxCollider) };
        assert_eq!(status, StatusCode::ComponentNotFound);

        clear_world_ptr();
    }

    #[test]
    fn collider_props_get_no_component_returns_not_found() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let mut out = FfiColliderProps {
            offset: FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            friction: 0.0,
            restitution: 0.0,
            density: 0.0,
            contact_skin: 0.0,
            is_trigger: 0,
            friction_combine: 0,
            restitution_combine: 0,
        };
        let status =
            unsafe { acacia_collider_props_get(entity, &mut out as *mut FfiColliderProps) };
        assert_eq!(status, StatusCode::ComponentNotFound);

        clear_world_ptr();
    }

    #[test]
    fn collider_props_get_null_ptr_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_collider_props_get(entity, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn collider_props_set_null_ptr_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe { acacia_collider_props_set(entity, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn collider_get_type_dead_entity_returns_entity_dead() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let mut disc: u8 = 0;
        let status = unsafe { acacia_collider_get_type(entity, &mut disc as *mut u8) };
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn collider_get_type_no_world_returns_internal_error() {
        clear_world_ptr();
        let mut disc: u8 = 0;
        let status = unsafe { acacia_collider_get_type(FfiEntity(1), &mut disc as *mut u8) };
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn trimesh_collider_set_stores_component() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();

        let vertices: [f32; 9] = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let indices: [u32; 3] = [0, 1, 2];

        let status = unsafe {
            acacia_trimesh_collider_set(entity, vertices.as_ptr(), 3, indices.as_ptr(), 1)
        };
        assert_eq!(status, StatusCode::Ok);

        let mut disc: u8 = 255;
        let status = unsafe { acacia_collider_get_type(entity, &mut disc as *mut u8) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(disc, COLLIDER_TYPE_TRIMESH);

        clear_world_ptr();
    }

    #[test]
    fn trimesh_collider_set_null_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe {
            acacia_trimesh_collider_set(entity, std::ptr::null(), 0, std::ptr::null(), 0)
        };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn heightfield_collider_set_stores_component() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();

        let heights: [f32; 4] = [0.0, 1.0, 2.0, 3.0];

        let status = unsafe {
            acacia_heightfield_collider_set(entity, heights.as_ptr(), 2, 2, 10.0, 1.0, 10.0)
        };
        assert_eq!(status, StatusCode::Ok);

        let mut disc: u8 = 255;
        let status = unsafe { acacia_collider_get_type(entity, &mut disc as *mut u8) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(disc, COLLIDER_TYPE_HEIGHTFIELD);

        clear_world_ptr();
    }

    #[test]
    fn heightfield_collider_set_null_returns_invalid_argument() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = unsafe {
            acacia_heightfield_collider_set(entity, std::ptr::null(), 0, 0, 1.0, 1.0, 1.0)
        };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }
}

//! C ABI bindings for the 2D physics surface.
//!
//! Mirrors `crates/acacia-scripting-ffi/src/ffi/{rigidbody,collider,physics_query,
//! layer}.rs` for the 2D world. Lives in this crate (rather than under
//! `acacia-scripting-ffi`) so the 2D physics surface can ship independently
//! of the 3D-only scripting-ffi grab bag — the symbols are linked together
//! into the runtime `cdylib` regardless.
//!
//! Scope: Stage 2 of the 2D physics roadmap, extended in Stage 3 with
//! Capsule / Polygon / Edge collider variants and Stage 4 with the embedded
//! `PhysicsMaterial2D` field on `ColliderProps2D`. The material itself is NOT
//! re-exported through `FfiColliderProps2D` — friction / restitution / combine
//! rules are configured from Rust via the node-descriptor TOML, matching the
//! 3D `acacia_physics::ffi` surface (which also omits `PhysicsMaterial` from
//! the FFI). Joints / character controller / compound colliders are still
//! deferred.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiBool, FfiEntity, FfiVec2, StatusCode};
use glam::Vec2;

use crate::components::{
    BodyType, CharacterController2D, Collider2D, ColliderProps2D, ForceMode2D, Interpolation2D,
    Joint2D, JointMotor2D, JointType2D, Rigidbody2D, World2DId,
};
use crate::layers::{CollisionMatrix2D, Layers2D};
use crate::queries::{PhysicsHit2D, PhysicsQuery2D, QueryShape2D, QueryTriggerMode2D};
use crate::resources::{ForceBuffer2D, Physics2DConfig, PhysicsWorld2D, PhysicsWorlds2D};
use crate::systems::CharacterMotionBuffer2D;

// ---------------------------------------------------------------------------
// FFI-safe value types for this module
// ---------------------------------------------------------------------------

pub const COLLIDER_2D_TYPE_CIRCLE: u8 = 0;
pub const COLLIDER_2D_TYPE_BOX: u8 = 1;
pub const COLLIDER_2D_TYPE_CAPSULE: u8 = 2;
pub const COLLIDER_2D_TYPE_POLYGON: u8 = 3;
pub const COLLIDER_2D_TYPE_EDGE: u8 = 4;

pub const FORCE_MODE_2D_FORCE: u8 = 0;
pub const FORCE_MODE_2D_IMPULSE: u8 = 1;

pub const INTERPOLATION_2D_NONE: u8 = 0;
pub const INTERPOLATION_2D_INTERPOLATE: u8 = 1;

pub const JOINT_TYPE_2D_FIXED: u8 = 0;
pub const JOINT_TYPE_2D_REVOLUTE: u8 = 1;
pub const JOINT_TYPE_2D_PRISMATIC: u8 = 2;
pub const JOINT_TYPE_2D_DISTANCE: u8 = 3;
pub const JOINT_TYPE_2D_SPRING: u8 = 4;

/// FFI-safe view of `Rigidbody2D`. Layout matches the generated `FfiRigidbody2D`
/// in `bindings/output/ffi_types.rs` (size 28, alignment 4).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiRigidbody2D {
    pub gravity_scale: f32,
    pub linear_damping: f32,
    pub angular_damping: f32,
    pub mass_override: f32,
    pub world_id: u32,
    pub freeze_position: FfiBVec2,
    pub body_type: u8,
    pub freeze_rotation: u8,
    pub ccd_enabled: u8,
    pub has_mass_override: u8,
    pub interpolation: u8,
}

/// 2-component bool vector packed as bytes. Mirrors generated `FfiBVec2`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FfiBVec2 {
    pub x: u8,
    pub y: u8,
}

/// FFI-safe view of `ColliderProps2D`. Note: the embedded `PhysicsMaterial2D`
/// is intentionally NOT mirrored here — matching the 3D `acacia_physics::ffi`
/// pattern, friction / restitution / combine rules are configured via the
/// node-descriptor TOML, not via direct C# API. Calls to
/// `acacia_collider_props_2d_set` preserve the existing material on the
/// entity (see `collider_props_from_ffi` below).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiColliderProps2D {
    pub offset: FfiVec2,
    pub density: f32,
    pub contact_skin: f32,
    pub is_trigger: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiCircleCollider2D {
    pub radius: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiBoxCollider2D {
    pub half_extents: FfiVec2,
}

/// Capsule whose axis is local Y.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiCapsuleCollider2D {
    pub half_height: f32,
    pub radius: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiEdgeCollider2D {
    pub a: FfiVec2,
    pub b: FfiVec2,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiLayers2D {
    pub bits: u32,
}

/// 2D physics query descriptor. Layout matches generated `FfiPhysicsQuery2DFfi`
/// (size 16, alignment 8) — `hit_backfaces` is omitted because rapier2d does
/// not expose it; the layout reserves a slot for forward compatibility.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiPhysicsQuery2D {
    pub layer_mask: u32,
    pub trigger_mode: u8,
    pub has_ignore: u8,
    pub reserved0: u8,
    pub reserved1: u8,
    pub ignore_entity: u64,
}

/// 2D raycast / shapecast hit result. Layout matches generated
/// `FfiRaycastHit2DFfi` (size 32, alignment 8).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiRaycastHit2D {
    pub point: FfiVec2,
    pub normal: FfiVec2,
    pub distance: f32,
    pub _padding: u32,
    pub entity: u64,
}

// ---------------------------------------------------------------------------
// Conversions
// ---------------------------------------------------------------------------

fn body_type_from_u8(value: u8) -> BodyType {
    match value {
        1 => BodyType::Kinematic,
        2 => BodyType::Static,
        _ => BodyType::Dynamic,
    }
}

fn body_type_to_u8(value: BodyType) -> u8 {
    match value {
        BodyType::Dynamic => 0,
        BodyType::Kinematic => 1,
        BodyType::Static => 2,
    }
}

fn interpolation_from_u8(value: u8) -> Interpolation2D {
    match value {
        1 => Interpolation2D::Interpolate,
        _ => Interpolation2D::None,
    }
}

fn interpolation_to_u8(value: Interpolation2D) -> u8 {
    match value {
        Interpolation2D::None => 0,
        Interpolation2D::Interpolate => 1,
    }
}

fn vec2_from_ffi(v: FfiVec2) -> Vec2 {
    Vec2::new(v.x, v.y)
}

fn vec2_to_ffi(v: Vec2) -> FfiVec2 {
    FfiVec2 { x: v.x, y: v.y }
}

pub(crate) fn rigidbody_to_ffi(rb: Rigidbody2D) -> FfiRigidbody2D {
    let (has_mass_override, mass_override) = match rb.mass_override {
        Some(m) => (1u8, m),
        None => (0u8, 0.0),
    };
    FfiRigidbody2D {
        gravity_scale: rb.gravity_scale,
        linear_damping: rb.linear_damping,
        angular_damping: rb.angular_damping,
        mass_override,
        world_id: rb.world.0,
        freeze_position: FfiBVec2 {
            x: rb.freeze_position.x as u8,
            y: rb.freeze_position.y as u8,
        },
        body_type: body_type_to_u8(rb.body_type),
        freeze_rotation: rb.freeze_rotation as u8,
        ccd_enabled: rb.ccd_enabled as u8,
        has_mass_override,
        interpolation: interpolation_to_u8(rb.interpolation),
    }
}

pub(crate) fn rigidbody_from_ffi(ffi: FfiRigidbody2D) -> Rigidbody2D {
    Rigidbody2D {
        body_type: body_type_from_u8(ffi.body_type),
        gravity_scale: ffi.gravity_scale,
        linear_damping: ffi.linear_damping,
        angular_damping: ffi.angular_damping,
        freeze_rotation: ffi.freeze_rotation != 0,
        freeze_position: glam::BVec2::new(ffi.freeze_position.x != 0, ffi.freeze_position.y != 0),
        ccd_enabled: ffi.ccd_enabled != 0,
        mass_override: if ffi.has_mass_override != 0 {
            Some(ffi.mass_override)
        } else {
            None
        },
        world: World2DId(ffi.world_id),
        interpolation: interpolation_from_u8(ffi.interpolation),
    }
}

fn collider_props_to_ffi(p: ColliderProps2D) -> FfiColliderProps2D {
    FfiColliderProps2D {
        offset: vec2_to_ffi(p.offset),
        density: p.density,
        contact_skin: p.contact_skin,
        is_trigger: p.is_trigger as u8,
    }
}

/// Build a `ColliderProps2D` from FFI, preserving `material` from an existing
/// component (when present) since the FFI struct does not carry material data.
fn collider_props_from_ffi(
    ffi: FfiColliderProps2D,
    prev: Option<ColliderProps2D>,
) -> ColliderProps2D {
    ColliderProps2D {
        offset: vec2_from_ffi(ffi.offset),
        is_trigger: ffi.is_trigger != 0,
        material: prev.map(|p| p.material).unwrap_or_default(),
        density: ffi.density,
        contact_skin: ffi.contact_skin,
    }
}

fn query_from_ffi(world: &World, query: FfiPhysicsQuery2D) -> PhysicsQuery2D {
    let layers = if query.layer_mask == u32::MAX {
        None
    } else {
        Some(query.layer_mask)
    };
    let queries_hit_triggers = world
        .get_resource::<Physics2DConfig>()
        .is_some_and(|_| true);
    let trigger_mode = match query.trigger_mode {
        1 => QueryTriggerMode2D::Ignore,
        2 => QueryTriggerMode2D::Collide,
        _ => {
            if queries_hit_triggers {
                QueryTriggerMode2D::Collide
            } else {
                QueryTriggerMode2D::Ignore
            }
        }
    };
    let ignore = if query.has_ignore != 0 {
        Some(Entity::from(FfiEntity(query.ignore_entity)))
    } else {
        None
    };
    PhysicsQuery2D {
        layers,
        trigger_mode,
        ignore,
    }
}

fn write_hit(out_hit: *mut FfiRaycastHit2D, hit: PhysicsHit2D) {
    unsafe {
        *out_hit = FfiRaycastHit2D {
            point: vec2_to_ffi(hit.point),
            normal: vec2_to_ffi(hit.normal),
            distance: hit.distance,
            _padding: 0,
            entity: FfiEntity::from(hit.entity).0,
        };
    }
}

fn copy_hits_to_buf(hits: Vec<PhysicsHit2D>, out_buf: *mut FfiRaycastHit2D, buf_len: i32) -> i32 {
    let count = hits.len().min(buf_len.max(0) as usize);
    for (i, hit) in hits.into_iter().take(count).enumerate() {
        unsafe {
            *out_buf.add(i) = FfiRaycastHit2D {
                point: vec2_to_ffi(hit.point),
                normal: vec2_to_ffi(hit.normal),
                distance: hit.distance,
                _padding: 0,
                entity: FfiEntity::from(hit.entity).0,
            };
        }
    }
    count as i32
}

fn copy_overlap_entities_to_buf(
    hits: Vec<crate::queries::OverlapHit2D>,
    out_buf: *mut FfiEntity,
    buf_len: i32,
) -> i32 {
    let count = hits.len().min(buf_len.max(0) as usize);
    for (i, hit) in hits.into_iter().take(count).enumerate() {
        unsafe {
            *out_buf.add(i) = FfiEntity::from(hit.entity);
        }
    }
    count as i32
}

// ---------------------------------------------------------------------------
// Rigidbody2D component get / set
// ---------------------------------------------------------------------------

/// Copy the entity's `Rigidbody2D` into `out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiRigidbody2D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody_2d_get(
    entity: FfiEntity,
    out: *mut FfiRigidbody2D,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<Rigidbody2D>(e) {
            Some(rb) => {
                unsafe { *out = rigidbody_to_ffi(*rb) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no Rigidbody2D");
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

/// Write the entity's `Rigidbody2D`. Adds the component if missing.
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiRigidbody2D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody_2d_set(
    entity: FfiEntity,
    data: *const FfiRigidbody2D,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let ffi = unsafe { *data };
    match with_world_mut(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let new_rb = rigidbody_from_ffi(ffi);
        // Match 3D behavior: if the body is being moved between worlds (or its
        // body_type changes such that rapier needs to rebuild), drop the live
        // rapier body so sync rebuilds it cleanly on the next step.
        let prev_meta = world
            .get_component::<Rigidbody2D>(e)
            .map(|prev| (prev.world, prev.body_type));
        let needs_rebuild = prev_meta
            .map(|(prev_world, prev_body_type)| {
                prev_world != new_rb.world || prev_body_type != new_rb.body_type
            })
            .unwrap_or(false);
        if needs_rebuild {
            let prev_world = prev_meta.map(|(w, _)| w).unwrap_or_default();
            if let Some(worlds) = world.get_resource_mut::<PhysicsWorlds2D>() {
                if let Some(pw) = worlds.get_mut(prev_world) {
                    if pw.lookup_body(e).is_some() {
                        pw.remove_body(e);
                    }
                }
            }
        }
        world.add_component(e, new_rb);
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
// Force application
// ---------------------------------------------------------------------------

fn push_force_entry<F: FnOnce(&mut ForceBuffer2D)>(entity: Entity, push: F) -> StatusCode {
    match with_world_mut(|world| {
        if !world.is_alive(entity) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_resource_mut::<ForceBuffer2D>() {
            Some(buf) => {
                push(buf);
                StatusCode::Ok
            }
            None => {
                set_last_error("ForceBuffer2D resource not found");
                StatusCode::InternalError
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

/// Queue a force (or impulse, depending on `mode`) for the next physics step.
///
/// `mode` is one of:
/// * 0 — `ForceMode2D::Force` (continuous force).
/// * 1 — `ForceMode2D::Impulse` (instant impulse).
///
/// # Safety
///
/// `force` must point to a valid, readable `FfiVec2`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody_2d_apply_force(
    entity: FfiEntity,
    force: *const FfiVec2,
    mode: u8,
) -> StatusCode {
    if force.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let f = unsafe { *force };
    let mode = match mode {
        FORCE_MODE_2D_IMPULSE => ForceMode2D::Impulse,
        _ => ForceMode2D::Force,
    };
    push_force_entry(Entity::from(entity), |buf| {
        buf.add(Entity::from(entity), vec2_from_ffi(f), mode);
    })
}

/// Queue an instant impulse. Equivalent to `apply_force` with mode = Impulse.
///
/// # Safety
///
/// `impulse` must point to a valid, readable `FfiVec2`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody_2d_apply_impulse(
    entity: FfiEntity,
    impulse: *const FfiVec2,
) -> StatusCode {
    if impulse.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let i = unsafe { *impulse };
    push_force_entry(Entity::from(entity), |buf| {
        buf.add_impulse(Entity::from(entity), vec2_from_ffi(i));
    })
}

/// Queue a continuous torque (scalar in 2D).
#[no_mangle]
pub extern "C" fn acacia_rigidbody_2d_apply_torque(entity: FfiEntity, torque: f32) -> StatusCode {
    push_force_entry(Entity::from(entity), |buf| {
        buf.add_torque(Entity::from(entity), torque);
    })
}

/// Queue an instant torque impulse (scalar in 2D).
#[no_mangle]
pub extern "C" fn acacia_rigidbody_2d_apply_torque_impulse(
    entity: FfiEntity,
    impulse: f32,
) -> StatusCode {
    push_force_entry(Entity::from(entity), |buf| {
        buf.add_torque_impulse(Entity::from(entity), impulse);
    })
}

// ---------------------------------------------------------------------------
// Linear / angular velocity get & set
// ---------------------------------------------------------------------------

fn entity_world_id(world: &World, entity: Entity) -> World2DId {
    world
        .get_component::<Rigidbody2D>(entity)
        .map(|rb| rb.world)
        .unwrap_or_default()
}

/// Read the linear velocity from the live rapier body.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiVec2`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody_2d_get_linear_velocity(
    entity: FfiEntity,
    out: *mut FfiVec2,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let world_id = entity_world_id(world, e);
        let Some(worlds) = world.get_resource::<PhysicsWorlds2D>() else {
            set_last_error("PhysicsWorlds2D resource not found");
            return StatusCode::InternalError;
        };
        let Some(pw) = worlds.get(world_id) else {
            set_last_error("entity's physics world has not been created");
            return StatusCode::ComponentNotFound;
        };
        match pw.linear_velocity(e) {
            Some(v) => {
                unsafe { *out = vec2_to_ffi(v) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no 2D physics body");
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

/// Set the linear velocity on the live rapier body.
///
/// # Safety
///
/// `velocity` must point to a valid, readable `FfiVec2`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody_2d_set_linear_velocity(
    entity: FfiEntity,
    velocity: *const FfiVec2,
) -> StatusCode {
    if velocity.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let v = unsafe { *velocity };
    match with_world_mut(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let world_id = entity_world_id(world, e);
        let Some(worlds) = world.get_resource_mut::<PhysicsWorlds2D>() else {
            set_last_error("PhysicsWorlds2D resource not found");
            return StatusCode::InternalError;
        };
        let Some(pw) = worlds.get_mut(world_id) else {
            set_last_error("entity's physics world has not been created");
            return StatusCode::ComponentNotFound;
        };
        if pw.lookup_body(e).is_none() {
            set_last_error("entity has no 2D physics body");
            return StatusCode::ComponentNotFound;
        }
        pw.set_linear_velocity(e, vec2_from_ffi(v));
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Read the angular velocity (scalar in 2D) from the live rapier body.
///
/// # Safety
///
/// `out` must point to a valid, writable `f32`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody_2d_get_angular_velocity(
    entity: FfiEntity,
    out: *mut f32,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let world_id = entity_world_id(world, e);
        let Some(worlds) = world.get_resource::<PhysicsWorlds2D>() else {
            set_last_error("PhysicsWorlds2D resource not found");
            return StatusCode::InternalError;
        };
        let Some(pw) = worlds.get(world_id) else {
            set_last_error("entity's physics world has not been created");
            return StatusCode::ComponentNotFound;
        };
        match pw.angular_velocity(e) {
            Some(av) => {
                unsafe { *out = av };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no 2D physics body");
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

/// Set the angular velocity (scalar in 2D) on the live rapier body.
#[no_mangle]
pub extern "C" fn acacia_rigidbody_2d_set_angular_velocity(
    entity: FfiEntity,
    velocity: f32,
) -> StatusCode {
    match with_world_mut(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let world_id = entity_world_id(world, e);
        let Some(worlds) = world.get_resource_mut::<PhysicsWorlds2D>() else {
            set_last_error("PhysicsWorlds2D resource not found");
            return StatusCode::InternalError;
        };
        let Some(pw) = worlds.get_mut(world_id) else {
            set_last_error("entity's physics world has not been created");
            return StatusCode::ComponentNotFound;
        };
        if pw.lookup_body(e).is_none() {
            set_last_error("entity has no 2D physics body");
            return StatusCode::ComponentNotFound;
        }
        pw.set_angular_velocity(e, velocity);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Wake a sleeping rigid body.
#[no_mangle]
pub extern "C" fn acacia_rigidbody_2d_wake_up(entity: FfiEntity) -> StatusCode {
    match with_world_mut(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let world_id = entity_world_id(world, e);
        let Some(worlds) = world.get_resource_mut::<PhysicsWorlds2D>() else {
            set_last_error("PhysicsWorlds2D resource not found");
            return StatusCode::InternalError;
        };
        let Some(pw) = worlds.get_mut(world_id) else {
            set_last_error("entity's physics world has not been created");
            return StatusCode::ComponentNotFound;
        };
        if pw.lookup_body(e).is_none() {
            set_last_error("entity has no 2D physics body");
            return StatusCode::ComponentNotFound;
        }
        pw.wake_up(e);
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
// Collider2D + ColliderProps2D
// ---------------------------------------------------------------------------

/// Write the variant discriminant of the entity's `Collider2D` to `out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `u8`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_collider_2d_get_type(
    entity: FfiEntity,
    out: *mut u8,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<Collider2D>(e) {
            Some(Collider2D::Circle { .. }) => {
                unsafe { *out = COLLIDER_2D_TYPE_CIRCLE };
                StatusCode::Ok
            }
            Some(Collider2D::Box { .. }) => {
                unsafe { *out = COLLIDER_2D_TYPE_BOX };
                StatusCode::Ok
            }
            Some(Collider2D::Capsule { .. }) => {
                unsafe { *out = COLLIDER_2D_TYPE_CAPSULE };
                StatusCode::Ok
            }
            Some(Collider2D::Polygon { .. }) => {
                unsafe { *out = COLLIDER_2D_TYPE_POLYGON };
                StatusCode::Ok
            }
            Some(Collider2D::Edge { .. }) => {
                unsafe { *out = COLLIDER_2D_TYPE_EDGE };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no Collider2D");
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

/// Copy the entity's `ColliderProps2D` into `out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiColliderProps2D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_collider_props_2d_get(
    entity: FfiEntity,
    out: *mut FfiColliderProps2D,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<ColliderProps2D>(e) {
            Some(props) => {
                unsafe { *out = collider_props_to_ffi(*props) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no ColliderProps2D");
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

/// Write the entity's `ColliderProps2D` (added if missing).
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiColliderProps2D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_collider_props_2d_set(
    entity: FfiEntity,
    data: *const FfiColliderProps2D,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let ffi = unsafe { *data };
    match with_world_mut(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        // Preserve the existing PhysicsMaterial2D when the C# side writes via
        // the FFI (the FFI struct does not carry material data).
        let prev = world.get_component::<ColliderProps2D>(e).copied();
        world.add_component(e, collider_props_from_ffi(ffi, prev));
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Read the entity's `Collider2D::Circle` data into `out`.
/// Returns `ComponentNotFound` if the collider is not a Circle.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiCircleCollider2D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_circle_collider_2d_get(
    entity: FfiEntity,
    out: *mut FfiCircleCollider2D,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<Collider2D>(e) {
            Some(Collider2D::Circle { radius }) => {
                unsafe { *out = FfiCircleCollider2D { radius: *radius } };
                StatusCode::Ok
            }
            Some(_) => {
                set_last_error("collider is not a Circle");
                StatusCode::ComponentNotFound
            }
            None => {
                set_last_error("entity has no Collider2D");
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

/// Replace the entity's `Collider2D` with `Circle`.
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiCircleCollider2D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_circle_collider_2d_set(
    entity: FfiEntity,
    data: *const FfiCircleCollider2D,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let ffi = unsafe { *data };
    match with_world_mut(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        world.add_component(e, Collider2D::Circle { radius: ffi.radius });
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Read the entity's `Collider2D::Box` data into `out`.
/// Returns `ComponentNotFound` if the collider is not a Box.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiBoxCollider2D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_box_collider_2d_get(
    entity: FfiEntity,
    out: *mut FfiBoxCollider2D,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<Collider2D>(e) {
            Some(Collider2D::Box { half_extents }) => {
                unsafe {
                    *out = FfiBoxCollider2D {
                        half_extents: vec2_to_ffi(*half_extents),
                    }
                };
                StatusCode::Ok
            }
            Some(_) => {
                set_last_error("collider is not a Box");
                StatusCode::ComponentNotFound
            }
            None => {
                set_last_error("entity has no Collider2D");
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

/// Replace the entity's `Collider2D` with `Box`.
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiBoxCollider2D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_box_collider_2d_set(
    entity: FfiEntity,
    data: *const FfiBoxCollider2D,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let ffi = unsafe { *data };
    match with_world_mut(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        world.add_component(
            e,
            Collider2D::Box {
                half_extents: vec2_from_ffi(ffi.half_extents),
            },
        );
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Read the entity's `Collider2D::Capsule` data into `out`. The capsule axis
/// is local Y. Returns `ComponentNotFound` if the collider is not a Capsule.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiCapsuleCollider2D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_capsule_collider_2d_get(
    entity: FfiEntity,
    out: *mut FfiCapsuleCollider2D,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<Collider2D>(e) {
            Some(Collider2D::Capsule {
                half_height,
                radius,
            }) => {
                unsafe {
                    *out = FfiCapsuleCollider2D {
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
                set_last_error("entity has no Collider2D");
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

/// Replace the entity's `Collider2D` with `Capsule`. The capsule axis is local Y.
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiCapsuleCollider2D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_capsule_collider_2d_set(
    entity: FfiEntity,
    data: *const FfiCapsuleCollider2D,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let ffi = unsafe { *data };
    match with_world_mut(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        world.add_component(
            e,
            Collider2D::Capsule {
                half_height: ffi.half_height,
                radius: ffi.radius,
            },
        );
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Replace the entity's `Collider2D` with `Polygon`. Vertices are read as
/// contiguous `(x, y)` `f32` pairs from `vertices_ptr` (`vertex_count` pairs).
/// The polygon must be convex with vertices in counter-clockwise order; the
/// rapier layer rejects non-convex input and the collider is then skipped.
///
/// # Safety
///
/// `vertices_ptr` must point to `vertex_count * 2` readable `f32` values.
/// Must not be null when `vertex_count > 0`.
#[no_mangle]
pub unsafe extern "C" fn acacia_polygon_collider_2d_set(
    entity: FfiEntity,
    vertices_ptr: *const f32,
    vertex_count: i32,
) -> StatusCode {
    if vertex_count < 0 {
        set_last_error("negative vertex_count");
        return StatusCode::InvalidArgument;
    }
    if vertex_count > 0 && vertices_ptr.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let vcount = vertex_count as usize;
    let vertices: Vec<Vec2> = if vcount == 0 {
        Vec::new()
    } else {
        let raw = unsafe { std::slice::from_raw_parts(vertices_ptr, vcount * 2) };
        raw.chunks_exact(2).map(|c| Vec2::new(c[0], c[1])).collect()
    };
    match with_world_mut(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        world.add_component(e, Collider2D::Polygon { vertices });
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Write the number of vertices on the entity's polygon collider to
/// `out_count`. If the collider is not a polygon, writes 0.
///
/// # Safety
///
/// `out_count` must point to a valid, writable `i32`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_polygon_collider_2d_get_vertex_count(
    entity: FfiEntity,
    out_count: *mut i32,
) -> StatusCode {
    if out_count.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<Collider2D>(e) {
            Some(Collider2D::Polygon { vertices }) => {
                unsafe { *out_count = vertices.len() as i32 };
                StatusCode::Ok
            }
            Some(_) => {
                unsafe { *out_count = 0 };
                set_last_error("collider is not a Polygon");
                StatusCode::ComponentNotFound
            }
            None => {
                unsafe { *out_count = 0 };
                set_last_error("entity has no Collider2D");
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

/// Copy up to `max_vertex_count` `(x, y)` pairs from the entity's polygon
/// collider into `out_buf` and return the number of vertices written. Returns
/// 0 if the collider is not a polygon or the entity is invalid.
///
/// # Safety
///
/// `out_buf` must point to a writable array of at least `max_vertex_count * 2`
/// `f32` values.
#[no_mangle]
pub unsafe extern "C" fn acacia_polygon_collider_2d_get_vertices(
    entity: FfiEntity,
    out_buf: *mut f32,
    max_vertex_count: i32,
) -> i32 {
    if out_buf.is_null() || max_vertex_count <= 0 {
        return 0;
    }
    let cap = max_vertex_count as usize;
    let written = with_world(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            return 0_usize;
        }
        match world.get_component::<Collider2D>(e) {
            Some(Collider2D::Polygon { vertices }) => {
                let count = vertices.len().min(cap);
                for (i, v) in vertices.iter().take(count).enumerate() {
                    unsafe {
                        *out_buf.add(i * 2) = v.x;
                        *out_buf.add(i * 2 + 1) = v.y;
                    }
                }
                count
            }
            _ => 0,
        }
    });
    written.unwrap_or(0) as i32
}

/// Read the entity's `Collider2D::Edge` data into `out`.
/// Returns `ComponentNotFound` if the collider is not an Edge.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiEdgeCollider2D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_edge_collider_2d_get(
    entity: FfiEntity,
    out: *mut FfiEdgeCollider2D,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<Collider2D>(e) {
            Some(Collider2D::Edge { a, b }) => {
                unsafe {
                    *out = FfiEdgeCollider2D {
                        a: vec2_to_ffi(*a),
                        b: vec2_to_ffi(*b),
                    }
                };
                StatusCode::Ok
            }
            Some(_) => {
                set_last_error("collider is not an Edge");
                StatusCode::ComponentNotFound
            }
            None => {
                set_last_error("entity has no Collider2D");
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

/// Replace the entity's `Collider2D` with `Edge`.
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiEdgeCollider2D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_edge_collider_2d_set(
    entity: FfiEntity,
    data: *const FfiEdgeCollider2D,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let ffi = unsafe { *data };
    match with_world_mut(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        world.add_component(
            e,
            Collider2D::Edge {
                a: vec2_from_ffi(ffi.a),
                b: vec2_from_ffi(ffi.b),
            },
        );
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
// Layers2D + CollisionMatrix2D
// ---------------------------------------------------------------------------

/// Read the entity's `Layers2D` component.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiLayers2D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_layers_2d(
    entity: FfiEntity,
    out: *mut FfiLayers2D,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<Layers2D>(e) {
            Some(layers) => {
                unsafe { *out = FfiLayers2D { bits: layers.bits } };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no Layers2D");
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

/// Write the entity's `Layers2D` component.
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiLayers2D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_set_layers_2d(
    entity: FfiEntity,
    data: *const FfiLayers2D,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let ffi = unsafe { *data };
    match with_world_mut(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        world.add_component(e, Layers2D::from_bits(ffi.bits));
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

fn layer_bounds_ok(a: u8, b: u8) -> bool {
    a < 32 && b < 32
}

/// Read whether layers `a` and `b` collide (writes 0 or 1 to `out`).
///
/// # Safety
///
/// `out` must point to a valid, writable `u8`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_collision_matrix_2d_get(
    layer_a: u8,
    layer_b: u8,
    out: *mut u8,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    if !layer_bounds_ok(layer_a, layer_b) {
        set_last_error("layer index out of range (must be < 32)");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let value = world
            .get_resource::<CollisionMatrix2D>()
            .map(|m| u8::from(m.can_collide(layer_a, layer_b)))
            .unwrap_or(1);
        unsafe { *out = value };
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Enable or disable a layer pair according to `can_collide` (non-zero = enable).
#[no_mangle]
pub extern "C" fn acacia_collision_matrix_2d_set(
    layer_a: u8,
    layer_b: u8,
    can_collide: u8,
) -> StatusCode {
    if !layer_bounds_ok(layer_a, layer_b) {
        set_last_error("layer index out of range (must be < 32)");
        return StatusCode::InvalidArgument;
    }
    match with_world_mut(|world| {
        let Some(matrix) = world.get_resource_mut::<CollisionMatrix2D>() else {
            set_last_error("CollisionMatrix2D resource not found");
            return StatusCode::InternalError;
        };
        if can_collide != 0 {
            matrix.enable(layer_a, layer_b);
        } else {
            matrix.disable(layer_a, layer_b);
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

#[no_mangle]
pub extern "C" fn acacia_collision_matrix_2d_enable(layer_a: u8, layer_b: u8) -> StatusCode {
    acacia_collision_matrix_2d_set(layer_a, layer_b, 1)
}

#[no_mangle]
pub extern "C" fn acacia_collision_matrix_2d_disable(layer_a: u8, layer_b: u8) -> StatusCode {
    acacia_collision_matrix_2d_set(layer_a, layer_b, 0)
}

// ---------------------------------------------------------------------------
// Gravity get / set
// ---------------------------------------------------------------------------

/// Read the current gravity vector for `world_id`.
///
/// # Safety
///
/// `out_gravity` must point to a valid, writable `FfiVec2`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_physics_2d_get_gravity(
    world_id: u32,
    out_gravity: *mut FfiVec2,
) -> StatusCode {
    if out_gravity.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let id = World2DId(world_id);
        if let Some(worlds) = world.get_resource::<PhysicsWorlds2D>() {
            if let Some(pw) = worlds.get(id) {
                unsafe { *out_gravity = vec2_to_ffi(pw.gravity) };
                return StatusCode::Ok;
            }
        }
        // Fall back to `Physics2DConfig.gravity` for world 0 if no world
        // exists yet.
        if world_id == 0 {
            if let Some(cfg) = world.get_resource::<Physics2DConfig>() {
                unsafe { *out_gravity = vec2_to_ffi(cfg.gravity) };
                return StatusCode::Ok;
            }
        }
        set_last_error("physics world not initialized for the given world id");
        StatusCode::ComponentNotFound
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Set the gravity vector for `world_id`. When `world_id == 0`, also updates
/// `Physics2DConfig.gravity` so future worlds inherit the new value.
///
/// # Safety
///
/// `gravity` must point to a valid, readable `FfiVec2`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_physics_2d_set_gravity(
    world_id: u32,
    gravity: *const FfiVec2,
) -> StatusCode {
    if gravity.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let g = unsafe { *gravity };
    let new_gravity = vec2_from_ffi(g);
    match with_world_mut(|world| {
        if world_id == 0 {
            if let Some(cfg) = world.get_resource_mut::<Physics2DConfig>() {
                cfg.gravity = new_gravity;
            }
        }
        let id = World2DId(world_id);
        let Some(worlds) = world.get_resource_mut::<PhysicsWorlds2D>() else {
            set_last_error("PhysicsWorlds2D resource not found");
            return StatusCode::InternalError;
        };
        if world_id == 0 {
            // Keep the registry-level default in sync with config.
            worlds.default_gravity = new_gravity;
        }
        // Create the world lazily so the call always succeeds for valid IDs.
        let pw = worlds.get_or_default(id);
        pw.gravity = new_gravity;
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
// Queries
// ---------------------------------------------------------------------------

fn with_physics_world<R>(world_id: u32, f: impl FnOnce(&World, &PhysicsWorld2D) -> R) -> Option<R> {
    with_world(|world| {
        let worlds = world.get_resource::<PhysicsWorlds2D>()?;
        let pw = worlds.get(World2DId(world_id))?;
        Some(f(world, pw))
    })
    .flatten()
}

/// Cast a 2D ray in `world_id` and return the closest hit.
///
/// # Safety
///
/// `out_hit` must point to a valid, writable `FfiRaycastHit2D`, or be null
/// (in which case `FALSE` is always returned).
#[no_mangle]
pub unsafe extern "C" fn acacia_physics_2d_raycast(
    world_id: u32,
    origin: FfiVec2,
    direction: FfiVec2,
    max_dist: f32,
    query: FfiPhysicsQuery2D,
    out_hit: *mut FfiRaycastHit2D,
) -> FfiBool {
    if out_hit.is_null() {
        return FfiBool::FALSE;
    }
    let result = with_physics_world(world_id, |world, pw| {
        let q = query_from_ffi(world, query);
        pw.raycast(vec2_from_ffi(origin), vec2_from_ffi(direction), max_dist, q)
    });
    if let Some(Some(hit)) = result {
        write_hit(out_hit, hit);
        FfiBool::TRUE
    } else {
        FfiBool::FALSE
    }
}

/// Cast a 2D ray and collect all hits.
///
/// # Safety
///
/// `out_buf` must point to a writable array of `buf_len` `FfiRaycastHit2D`.
#[no_mangle]
pub unsafe extern "C" fn acacia_physics_2d_raycast_all(
    world_id: u32,
    origin: FfiVec2,
    direction: FfiVec2,
    max_dist: f32,
    query: FfiPhysicsQuery2D,
    out_buf: *mut FfiRaycastHit2D,
    buf_len: i32,
) -> i32 {
    if out_buf.is_null() || buf_len <= 0 {
        return 0;
    }
    let hits = with_physics_world(world_id, |world, pw| {
        let q = query_from_ffi(world, query);
        pw.raycast_all(vec2_from_ffi(origin), vec2_from_ffi(direction), max_dist, q)
    });
    match hits {
        Some(hits) => copy_hits_to_buf(hits, out_buf, buf_len),
        None => 0,
    }
}

/// Cast a 2D circle along a direction.
///
/// # Safety
///
/// `out_hit` must point to a valid, writable `FfiRaycastHit2D`, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_physics_2d_shapecast_circle(
    world_id: u32,
    origin: FfiVec2,
    angle: f32,
    radius: f32,
    direction: FfiVec2,
    max_dist: f32,
    query: FfiPhysicsQuery2D,
    out_hit: *mut FfiRaycastHit2D,
) -> FfiBool {
    if out_hit.is_null() {
        return FfiBool::FALSE;
    }
    let result = with_physics_world(world_id, |world, pw| {
        let q = query_from_ffi(world, query);
        pw.shapecast(
            QueryShape2D::Circle { radius },
            vec2_from_ffi(origin),
            angle,
            vec2_from_ffi(direction),
            max_dist,
            q,
        )
    });
    if let Some(Some(hit)) = result {
        write_hit(out_hit, hit);
        FfiBool::TRUE
    } else {
        FfiBool::FALSE
    }
}

/// Cast a 2D (rotated) box along a direction.
///
/// # Safety
///
/// `out_hit` must point to a valid, writable `FfiRaycastHit2D`, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_physics_2d_shapecast_box(
    world_id: u32,
    origin: FfiVec2,
    angle: f32,
    half_extents: FfiVec2,
    direction: FfiVec2,
    max_dist: f32,
    query: FfiPhysicsQuery2D,
    out_hit: *mut FfiRaycastHit2D,
) -> FfiBool {
    if out_hit.is_null() {
        return FfiBool::FALSE;
    }
    let result = with_physics_world(world_id, |world, pw| {
        let q = query_from_ffi(world, query);
        pw.shapecast(
            QueryShape2D::Box {
                half_extents: vec2_from_ffi(half_extents),
            },
            vec2_from_ffi(origin),
            angle,
            vec2_from_ffi(direction),
            max_dist,
            q,
        )
    });
    if let Some(Some(hit)) = result {
        write_hit(out_hit, hit);
        FfiBool::TRUE
    } else {
        FfiBool::FALSE
    }
}

/// Find all entities whose colliders overlap a circle.
///
/// # Safety
///
/// `out_buf` must point to a writable array of `buf_len` `FfiEntity`.
#[no_mangle]
pub unsafe extern "C" fn acacia_physics_2d_overlap_circle(
    world_id: u32,
    center: FfiVec2,
    radius: f32,
    query: FfiPhysicsQuery2D,
    out_buf: *mut FfiEntity,
    buf_len: i32,
) -> i32 {
    if out_buf.is_null() || buf_len <= 0 {
        return 0;
    }
    let hits = with_physics_world(world_id, |world, pw| {
        let q = query_from_ffi(world, query);
        pw.overlap_circle(vec2_from_ffi(center), radius, q)
    });
    match hits {
        Some(hits) => copy_overlap_entities_to_buf(hits, out_buf, buf_len),
        None => 0,
    }
}

/// Find all entities whose colliders overlap a (rotated) box.
///
/// # Safety
///
/// `out_buf` must point to a writable array of `buf_len` `FfiEntity`.
#[no_mangle]
pub unsafe extern "C" fn acacia_physics_2d_overlap_box(
    world_id: u32,
    center: FfiVec2,
    angle: f32,
    half_extents: FfiVec2,
    query: FfiPhysicsQuery2D,
    out_buf: *mut FfiEntity,
    buf_len: i32,
) -> i32 {
    if out_buf.is_null() || buf_len <= 0 {
        return 0;
    }
    let hits = with_physics_world(world_id, |world, pw| {
        let q = query_from_ffi(world, query);
        pw.overlap_box(vec2_from_ffi(center), vec2_from_ffi(half_extents), angle, q)
    });
    match hits {
        Some(hits) => copy_overlap_entities_to_buf(hits, out_buf, buf_len),
        None => 0,
    }
}

/// Find all entities whose colliders contain the given 2D point.
///
/// # Safety
///
/// `out_buf` must point to a writable array of `buf_len` `FfiEntity`.
#[no_mangle]
pub unsafe extern "C" fn acacia_physics_2d_point_inside(
    world_id: u32,
    point: FfiVec2,
    query: FfiPhysicsQuery2D,
    out_buf: *mut FfiEntity,
    buf_len: i32,
) -> i32 {
    if out_buf.is_null() || buf_len <= 0 {
        return 0;
    }
    let hits = with_physics_world(world_id, |world, pw| {
        let q = query_from_ffi(world, query);
        pw.point_inside(vec2_from_ffi(point), q)
    });
    match hits {
        Some(hits) => copy_overlap_entities_to_buf(hits, out_buf, buf_len),
        None => 0,
    }
}

// ---------------------------------------------------------------------------
// Joint2D FFI
// ---------------------------------------------------------------------------

/// FFI-safe view of `Joint2D`. Layout matches the generated `FfiJoint2D` in
/// `bindings/output/ffi_types.rs`. Mirrors the 3D `FfiJoint` (minus the Z
/// components and `Spherical`/`Generic` variants).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiJoint2D {
    pub connected_entity: u64,
    pub joint_type: u8,
    pub anchor_a_x: f32,
    pub anchor_a_y: f32,
    pub anchor_b_x: f32,
    pub anchor_b_y: f32,
    pub axis_x: f32,
    pub axis_y: f32,
    pub min_limit: f32,
    pub max_limit: f32,
    pub stiffness: f32,
    pub damping: f32,
    pub max_force: f32,
    pub break_force: f32,
    pub break_torque: f32,
    pub enable_collision: u8,
    pub has_limits: u8,
    pub has_motor: u8,
}

fn joint_type_to_u8(jt: &JointType2D) -> u8 {
    match jt {
        JointType2D::Fixed => JOINT_TYPE_2D_FIXED,
        JointType2D::Revolute { .. } => JOINT_TYPE_2D_REVOLUTE,
        JointType2D::Prismatic { .. } => JOINT_TYPE_2D_PRISMATIC,
        JointType2D::Distance { .. } => JOINT_TYPE_2D_DISTANCE,
        JointType2D::Spring { .. } => JOINT_TYPE_2D_SPRING,
    }
}

fn joint_to_ffi(joint: &Joint2D) -> FfiJoint2D {
    let mut ffi = FfiJoint2D {
        connected_entity: FfiEntity::from(joint.body_b).0,
        joint_type: joint_type_to_u8(&joint.joint_type),
        anchor_a_x: joint.anchor_a.x,
        anchor_a_y: joint.anchor_a.y,
        anchor_b_x: joint.anchor_b.x,
        anchor_b_y: joint.anchor_b.y,
        axis_x: 1.0,
        axis_y: 0.0,
        min_limit: 0.0,
        max_limit: 0.0,
        stiffness: 0.0,
        damping: 0.0,
        max_force: f32::MAX,
        break_force: joint.break_force.unwrap_or(f32::MAX),
        break_torque: joint.break_torque.unwrap_or(f32::MAX),
        enable_collision: u8::from(joint.enable_collision),
        has_limits: 0,
        has_motor: 0,
    };
    match &joint.joint_type {
        JointType2D::Fixed => {}
        JointType2D::Revolute { limits, motor } => {
            if let Some((min, max)) = limits {
                ffi.has_limits = 1;
                ffi.min_limit = *min;
                ffi.max_limit = *max;
            }
            if let Some(m) = motor {
                ffi.has_motor = 1;
                ffi.stiffness = m.stiffness;
                ffi.damping = m.damping;
                ffi.max_force = m.max_force;
            }
        }
        JointType2D::Prismatic {
            axis,
            limits,
            motor,
        } => {
            ffi.axis_x = axis.x;
            ffi.axis_y = axis.y;
            if let Some((min, max)) = limits {
                ffi.has_limits = 1;
                ffi.min_limit = *min;
                ffi.max_limit = *max;
            }
            if let Some(m) = motor {
                ffi.has_motor = 1;
                ffi.stiffness = m.stiffness;
                ffi.damping = m.damping;
                ffi.max_force = m.max_force;
            }
        }
        JointType2D::Distance { max_distance } => {
            ffi.max_limit = *max_distance;
        }
        JointType2D::Spring {
            rest_length,
            stiffness,
            damping,
        } => {
            ffi.min_limit = *rest_length;
            ffi.stiffness = *stiffness;
            ffi.damping = *damping;
        }
    }
    ffi
}

fn ffi_to_joint(ffi: FfiJoint2D) -> Joint2D {
    let joint_type = match ffi.joint_type {
        JOINT_TYPE_2D_REVOLUTE => JointType2D::Revolute {
            limits: if ffi.has_limits != 0 {
                Some((ffi.min_limit, ffi.max_limit))
            } else {
                None
            },
            motor: if ffi.has_motor != 0 {
                Some(JointMotor2D {
                    stiffness: ffi.stiffness,
                    damping: ffi.damping,
                    max_force: ffi.max_force,
                    ..Default::default()
                })
            } else {
                None
            },
        },
        JOINT_TYPE_2D_PRISMATIC => JointType2D::Prismatic {
            axis: Vec2::new(ffi.axis_x, ffi.axis_y),
            limits: if ffi.has_limits != 0 {
                Some((ffi.min_limit, ffi.max_limit))
            } else {
                None
            },
            motor: if ffi.has_motor != 0 {
                Some(JointMotor2D {
                    stiffness: ffi.stiffness,
                    damping: ffi.damping,
                    max_force: ffi.max_force,
                    ..Default::default()
                })
            } else {
                None
            },
        },
        JOINT_TYPE_2D_DISTANCE => JointType2D::Distance {
            max_distance: ffi.max_limit,
        },
        JOINT_TYPE_2D_SPRING => JointType2D::Spring {
            rest_length: ffi.min_limit,
            stiffness: ffi.stiffness,
            damping: ffi.damping,
        },
        _ => JointType2D::Fixed,
    };

    Joint2D {
        // body_a is the joint-owning entity in C# usage; the script-side
        // model is "the entity owning the Joint component is body_a, and
        // ConnectedBody (body_b) is what's exposed in the FFI struct". The
        // Rust set helper restores body_a from the live component when
        // updating, so the placeholder here is harmless.
        body_a: Entity::from(FfiEntity(0)),
        body_b: Entity::from(FfiEntity(ffi.connected_entity)),
        joint_type,
        anchor_a: Vec2::new(ffi.anchor_a_x, ffi.anchor_a_y),
        anchor_b: Vec2::new(ffi.anchor_b_x, ffi.anchor_b_y),
        break_force: if ffi.break_force >= f32::MAX {
            None
        } else {
            Some(ffi.break_force)
        },
        break_torque: if ffi.break_torque >= f32::MAX {
            None
        } else {
            Some(ffi.break_torque)
        },
        enable_collision: ffi.enable_collision != 0,
        broken: false,
    }
}

/// Read the entity's `Joint2D` into `out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiJoint2D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_joint_2d_get(
    entity: FfiEntity,
    out: *mut FfiJoint2D,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<Joint2D>(e) {
            Some(joint) => {
                unsafe { *out = joint_to_ffi(joint) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no Joint2D");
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

/// Write the entity's `Joint2D`. Adds the component if missing. The
/// `body_a` field is preserved from any pre-existing `Joint2D` on the entity
/// (the FFI struct does not carry it — the script-side model is that
/// `body_a` is the joint-owning entity itself).
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiJoint2D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_joint_2d_set(
    entity: FfiEntity,
    data: *const FfiJoint2D,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let ffi = unsafe { *data };
    match with_world_mut(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let mut new_joint = ffi_to_joint(ffi);
        // Preserve body_a from the existing component, falling back to the
        // joint entity itself (matches the script-side model).
        new_joint.body_a = world
            .get_component::<Joint2D>(e)
            .map(|prev| prev.body_a)
            .unwrap_or(e);
        world.add_component(e, new_joint);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Remove the `Joint2D` component from an entity.
///
/// # Safety
///
/// The world pointer must be set before calling.
#[no_mangle]
pub unsafe extern "C" fn acacia_joint_2d_remove(entity: FfiEntity) -> StatusCode {
    match with_world_mut(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        world.remove_component::<Joint2D>(e);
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
// CharacterController2D — mirrors `acacia_character_*` in
// `crates/acacia-scripting-ffi/src/ffi/character.rs`, modulo Vec3 → Vec2.
// ---------------------------------------------------------------------------

/// Queue a 2D character movement for the current frame. The actual motion is
/// resolved by `character_move_2d` in `Phase::Update` with slide / step /
/// ground-detection logic.
#[no_mangle]
pub extern "C" fn acacia_character_controller_2d_move(
    entity: FfiEntity,
    x: f32,
    y: f32,
) -> StatusCode {
    match with_world_mut(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_resource_mut::<CharacterMotionBuffer2D>() {
            Some(buffer) => {
                buffer.add_motion(e, Vec2::new(x, y));
                StatusCode::Ok
            }
            None => {
                set_last_error("CharacterMotionBuffer2D resource not found");
                StatusCode::InternalError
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

/// Read whether the 2D character controller is grounded.
///
/// # Safety
///
/// `out` must point to a valid, writable `u8`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_character_controller_2d_get_is_grounded(
    entity: FfiEntity,
    out: *mut u8,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<CharacterController2D>(e) {
            Some(cc) => {
                unsafe { *out = if cc.is_grounded { 1 } else { 0 } };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no CharacterController2D");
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

/// Read the 2D ground-surface normal under the character.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiVec2`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_character_controller_2d_get_ground_normal(
    entity: FfiEntity,
    out: *mut FfiVec2,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<CharacterController2D>(e) {
            Some(cc) => {
                unsafe { *out = vec2_to_ffi(cc.ground_normal) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no CharacterController2D");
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

/// Read the 2D character displacement from the last move resolution.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiVec2`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_character_controller_2d_get_velocity(
    entity: FfiEntity,
    out: *mut FfiVec2,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<CharacterController2D>(e) {
            Some(cc) => {
                unsafe { *out = vec2_to_ffi(cc.velocity) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no CharacterController2D");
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

/// Set the 2D character controller's skin width.
#[no_mangle]
pub extern "C" fn acacia_character_controller_2d_set_skin_width(
    entity: FfiEntity,
    value: f32,
) -> StatusCode {
    match with_world_mut(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component_mut::<CharacterController2D>(e) {
            Some(cc) => {
                cc.skin_width = value;
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no CharacterController2D");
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

/// Set the 2D character controller's slope limit (radians).
#[no_mangle]
pub extern "C" fn acacia_character_controller_2d_set_slope_limit(
    entity: FfiEntity,
    value: f32,
) -> StatusCode {
    match with_world_mut(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component_mut::<CharacterController2D>(e) {
            Some(cc) => {
                cc.slope_limit = value;
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no CharacterController2D");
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

/// Set the 2D character controller's step height.
#[no_mangle]
pub extern "C" fn acacia_character_controller_2d_set_step_height(
    entity: FfiEntity,
    value: f32,
) -> StatusCode {
    match with_world_mut(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component_mut::<CharacterController2D>(e) {
            Some(cc) => {
                cc.step_height = value;
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no CharacterController2D");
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

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::World;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<Rigidbody2D>("Rigidbody2D");
        world.register_component::<Collider2D>("Collider2D");
        world.register_component::<ColliderProps2D>("ColliderProps2D");
        world.register_component::<Layers2D>("Layers2D");
        world.insert_resource(ForceBuffer2D::default());
        world.insert_resource(PhysicsWorlds2D::default());
        world.insert_resource(CollisionMatrix2D::default());
        world.insert_resource(Physics2DConfig::default());
        world
    }

    #[test]
    fn ffi_rigidbody_2d_layout() {
        assert_eq!(std::mem::size_of::<FfiRigidbody2D>(), 28);
        assert_eq!(std::mem::align_of::<FfiRigidbody2D>(), 4);
    }

    #[test]
    fn ffi_collider_props_2d_layout() {
        assert_eq!(std::mem::size_of::<FfiColliderProps2D>(), 20);
        assert_eq!(std::mem::align_of::<FfiColliderProps2D>(), 4);
    }

    #[test]
    fn ffi_raycast_hit_2d_layout() {
        assert_eq!(std::mem::size_of::<FfiRaycastHit2D>(), 32);
        assert_eq!(std::mem::align_of::<FfiRaycastHit2D>(), 8);
    }

    #[test]
    fn ffi_physics_query_2d_layout() {
        assert_eq!(std::mem::size_of::<FfiPhysicsQuery2D>(), 16);
        assert_eq!(std::mem::align_of::<FfiPhysicsQuery2D>(), 8);
    }

    #[test]
    fn ffi_layers_2d_layout() {
        assert_eq!(std::mem::size_of::<FfiLayers2D>(), 4);
        assert_eq!(std::mem::align_of::<FfiLayers2D>(), 4);
    }

    #[test]
    fn ffi_bvec2_layout() {
        assert_eq!(std::mem::size_of::<FfiBVec2>(), 2);
        assert_eq!(std::mem::align_of::<FfiBVec2>(), 1);
    }

    #[test]
    fn raycast_null_out_returns_false() {
        let q = FfiPhysicsQuery2D {
            layer_mask: u32::MAX,
            trigger_mode: 0,
            has_ignore: 0,
            reserved0: 0,
            reserved1: 0,
            ignore_entity: 0,
        };
        let zero = FfiVec2 { x: 0.0, y: 0.0 };
        let result =
            unsafe { acacia_physics_2d_raycast(0, zero, zero, 1.0, q, std::ptr::null_mut()) };
        assert_eq!(result, FfiBool::FALSE);
    }

    #[test]
    fn collision_matrix_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let mut out: u8 = 0;
        assert_eq!(
            unsafe { acacia_collision_matrix_2d_get(1, 2, &mut out) },
            StatusCode::Ok
        );
        assert_eq!(out, 1);
        assert_eq!(acacia_collision_matrix_2d_disable(1, 2), StatusCode::Ok);
        assert_eq!(
            unsafe { acacia_collision_matrix_2d_get(1, 2, &mut out) },
            StatusCode::Ok
        );
        assert_eq!(out, 0);
        assert_eq!(acacia_collision_matrix_2d_enable(1, 2), StatusCode::Ok);
        assert_eq!(
            unsafe { acacia_collision_matrix_2d_get(1, 2, &mut out) },
            StatusCode::Ok
        );
        assert_eq!(out, 1);

        clear_world_ptr();
    }

    #[test]
    fn collision_matrix_layer_oob_invalid() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let mut out: u8 = 0;
        assert_eq!(
            unsafe { acacia_collision_matrix_2d_get(32, 0, &mut out) },
            StatusCode::InvalidArgument
        );
        clear_world_ptr();
    }

    #[test]
    fn rigidbody_2d_set_and_get_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let e = acacia_scripting_core::ffi::entity::acacia_entity_create();

        let rb = FfiRigidbody2D {
            gravity_scale: 0.5,
            linear_damping: 0.1,
            angular_damping: 0.2,
            mass_override: 7.5,
            world_id: 0,
            freeze_position: FfiBVec2 { x: 1, y: 0 },
            body_type: 1,
            freeze_rotation: 1,
            ccd_enabled: 1,
            has_mass_override: 1,
            interpolation: 1,
        };
        assert_eq!(unsafe { acacia_rigidbody_2d_set(e, &rb) }, StatusCode::Ok);
        let mut out = rb;
        out.gravity_scale = 0.0;
        assert_eq!(
            unsafe { acacia_rigidbody_2d_get(e, &mut out) },
            StatusCode::Ok
        );
        assert_eq!(out.gravity_scale, 0.5);
        assert_eq!(out.linear_damping, 0.1);
        assert_eq!(out.angular_damping, 0.2);
        assert_eq!(out.mass_override, 7.5);
        assert_eq!(out.body_type, 1);
        assert_eq!(out.freeze_rotation, 1);
        assert_eq!(out.freeze_position.x, 1);
        assert_eq!(out.freeze_position.y, 0);
        assert_eq!(out.ccd_enabled, 1);
        assert_eq!(out.has_mass_override, 1);
        assert_eq!(out.interpolation, 1);

        clear_world_ptr();
    }

    #[test]
    fn collider_2d_set_then_get_type() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let e = acacia_scripting_core::ffi::entity::acacia_entity_create();

        let circle = FfiCircleCollider2D { radius: 2.0 };
        assert_eq!(
            unsafe { acacia_circle_collider_2d_set(e, &circle) },
            StatusCode::Ok
        );
        let mut disc: u8 = 255;
        assert_eq!(
            unsafe { acacia_collider_2d_get_type(e, &mut disc) },
            StatusCode::Ok
        );
        assert_eq!(disc, COLLIDER_2D_TYPE_CIRCLE);

        // Switching to Box.
        let bx = FfiBoxCollider2D {
            half_extents: FfiVec2 { x: 0.5, y: 0.5 },
        };
        assert_eq!(
            unsafe { acacia_box_collider_2d_set(e, &bx) },
            StatusCode::Ok
        );
        assert_eq!(
            unsafe { acacia_collider_2d_get_type(e, &mut disc) },
            StatusCode::Ok
        );
        assert_eq!(disc, COLLIDER_2D_TYPE_BOX);

        clear_world_ptr();
    }

    #[test]
    fn collider_props_2d_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let e = acacia_scripting_core::ffi::entity::acacia_entity_create();

        let p = FfiColliderProps2D {
            offset: FfiVec2 { x: 1.0, y: -2.0 },
            density: 3.0,
            contact_skin: 0.05,
            is_trigger: 1,
        };
        assert_eq!(
            unsafe { acacia_collider_props_2d_set(e, &p) },
            StatusCode::Ok
        );
        let mut out = p;
        out.density = 0.0;
        assert_eq!(
            unsafe { acacia_collider_props_2d_get(e, &mut out) },
            StatusCode::Ok
        );
        assert_eq!(out.offset.x, 1.0);
        assert_eq!(out.offset.y, -2.0);
        assert_eq!(out.density, 3.0);
        assert_eq!(out.contact_skin, 0.05);
        assert_eq!(out.is_trigger, 1);

        clear_world_ptr();
    }

    #[test]
    fn gravity_get_set_default_world() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let new_gravity = FfiVec2 { x: 0.0, y: -42.0 };
        assert_eq!(
            unsafe { acacia_physics_2d_set_gravity(0, &new_gravity) },
            StatusCode::Ok
        );
        let mut out = FfiVec2 { x: 0.0, y: 0.0 };
        assert_eq!(
            unsafe { acacia_physics_2d_get_gravity(0, &mut out) },
            StatusCode::Ok
        );
        assert_eq!(out.y, -42.0);

        clear_world_ptr();
    }

    #[test]
    fn apply_force_buffer_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let e = acacia_scripting_core::ffi::entity::acacia_entity_create();

        let f = FfiVec2 { x: 1.0, y: 2.0 };
        assert_eq!(
            unsafe { acacia_rigidbody_2d_apply_force(e, &f, FORCE_MODE_2D_IMPULSE) },
            StatusCode::Ok
        );
        let buf = world.get_resource::<ForceBuffer2D>().unwrap();
        assert_eq!(buf.len(), 1);

        clear_world_ptr();
    }

    #[test]
    fn layers_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let e = acacia_scripting_core::ffi::entity::acacia_entity_create();

        let layers = FfiLayers2D { bits: 0xdead_beef };
        assert_eq!(
            unsafe { acacia_entity_set_layers_2d(e, &layers) },
            StatusCode::Ok
        );
        let mut out = FfiLayers2D { bits: 0 };
        assert_eq!(
            unsafe { acacia_entity_get_layers_2d(e, &mut out) },
            StatusCode::Ok
        );
        assert_eq!(out.bits, 0xdead_beef);

        clear_world_ptr();
    }
}

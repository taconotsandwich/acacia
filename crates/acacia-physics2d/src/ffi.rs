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
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiBool, FfiEntity, FfiVec2, StatusCode};
use glam::Vec2;

use crate::components::{
    BodyType, CharacterController2D, Collider2D, ColliderProps2D, Interpolation2D, Joint2D,
    JointMotor2D, JointType2D, Rigidbody2D, World2DId,
};
use crate::layers::{CollisionMatrix2D, Layers2D};
use crate::queries::{PhysicsHit2D, PhysicsQuery2D, QueryShape2D, QueryTriggerMode2D};
use crate::resources::{Physics2DConfig, PhysicsWorld2D, PhysicsWorlds2D};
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

const COLLIDER_2D_KIND_KEY: &str = "acacia.collider2d.kind";
const COLLIDER_2D_PROPS_KEY: &str = "acacia.collider2d.props";
const COLLIDER_2D_CIRCLE_KEY: &str = "acacia.collider2d.circle";
const COLLIDER_2D_BOX_KEY: &str = "acacia.collider2d.box";
const COLLIDER_2D_CAPSULE_KEY: &str = "acacia.collider2d.capsule";
const COLLIDER_2D_EDGE_KEY: &str = "acacia.collider2d.edge";
const COLLIDER_2D_POLYGON_KEY: &str = "acacia.collider2d.polygon";
const LAYERS_2D_KEY: &str = "acacia.layers2d.value";
const JOINT_2D_KEY: &str = "acacia.joint2d.value";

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

fn invalid_ffi<T>(message: &str) -> Result<T, StatusCode> {
    set_last_error(message);
    Err(StatusCode::InvalidArgument)
}

fn require_non_negative(value: f32, name: &str) -> Result<f32, StatusCode> {
    if !value.is_finite() || value < 0.0 {
        return invalid_ffi(&format!("{name} must be finite and non-negative"));
    }
    Ok(value)
}

fn require_positive(value: f32, name: &str) -> Result<f32, StatusCode> {
    if !value.is_finite() || value <= 0.0 {
        return invalid_ffi(&format!("{name} must be finite and greater than zero"));
    }
    Ok(value)
}

fn require_finite(value: f32, name: &str) -> Result<f32, StatusCode> {
    if !value.is_finite() {
        return invalid_ffi(&format!("{name} must be finite"));
    }
    Ok(value)
}

fn body_type_from_u8(value: u8) -> Result<BodyType, StatusCode> {
    match value {
        0 => Ok(BodyType::Dynamic),
        1 => Ok(BodyType::Kinematic),
        2 => Ok(BodyType::Static),
        _ => invalid_ffi("invalid BodyType2D"),
    }
}

fn body_type_to_u8(value: BodyType) -> u8 {
    match value {
        BodyType::Dynamic => 0,
        BodyType::Kinematic => 1,
        BodyType::Static => 2,
    }
}

fn interpolation_from_u8(value: u8) -> Result<Interpolation2D, StatusCode> {
    match value {
        INTERPOLATION_2D_NONE => Ok(Interpolation2D::None),
        INTERPOLATION_2D_INTERPOLATE => Ok(Interpolation2D::Interpolate),
        _ => invalid_ffi("invalid Interpolation2D"),
    }
}

fn interpolation_to_u8(value: Interpolation2D) -> u8 {
    match value {
        Interpolation2D::None => 0,
        Interpolation2D::Interpolate => 1,
    }
}

pub fn vec2_from_ffi(v: FfiVec2) -> Vec2 {
    Vec2::new(v.x, v.y)
}

pub fn vec2_to_ffi(v: Vec2) -> FfiVec2 {
    FfiVec2 { x: v.x, y: v.y }
}

fn vec2_from_ffi_checked(value: FfiVec2, name: &str) -> Result<Vec2, StatusCode> {
    if !value.x.is_finite() || !value.y.is_finite() {
        return invalid_ffi(&format!("{name} must contain only finite values"));
    }
    Ok(Vec2::new(value.x, value.y))
}

fn nonzero_vec2_from_ffi_checked(value: FfiVec2, name: &str) -> Result<Vec2, StatusCode> {
    let value = vec2_from_ffi_checked(value, name)?;
    let length_squared = value.length_squared();
    if !length_squared.is_finite() || length_squared <= 0.0 {
        return invalid_ffi(&format!("{name} must not be the zero vector"));
    }
    Ok(value)
}

fn require_positive_vec2(value: FfiVec2, name: &str) -> Result<Vec2, StatusCode> {
    let value = vec2_from_ffi_checked(value, name)?;
    if value.x <= 0.0 || value.y <= 0.0 {
        return invalid_ffi(&format!("{name} components must be greater than zero"));
    }
    Ok(value)
}

pub fn rigidbody_to_ffi(rb: Rigidbody2D) -> FfiRigidbody2D {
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

pub fn rigidbody_from_ffi(ffi: FfiRigidbody2D) -> Result<Rigidbody2D, StatusCode> {
    Ok(Rigidbody2D {
        body_type: body_type_from_u8(ffi.body_type)?,
        gravity_scale: require_non_negative(ffi.gravity_scale, "2D rigidbody gravity scale")?,
        linear_damping: require_non_negative(ffi.linear_damping, "2D rigidbody linear damping")?,
        angular_damping: require_non_negative(ffi.angular_damping, "2D rigidbody angular damping")?,
        freeze_rotation: ffi.freeze_rotation != 0,
        freeze_position: glam::BVec2::new(ffi.freeze_position.x != 0, ffi.freeze_position.y != 0),
        ccd_enabled: ffi.ccd_enabled != 0,
        mass_override: if ffi.has_mass_override != 0 {
            Some(require_positive(
                ffi.mass_override,
                "2D rigidbody mass override",
            )?)
        } else {
            None
        },
        world: World2DId(ffi.world_id),
        interpolation: interpolation_from_u8(ffi.interpolation)?,
    })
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

fn pending_collider_2d_kind(entity: Entity) -> Option<u8> {
    script_commands::overlay_get_value(entity, COLLIDER_2D_KIND_KEY)
}

fn defer_collider_2d_kind(entity: Entity, kind: u8) {
    script_commands::overlay_record_value(entity, COLLIDER_2D_KIND_KEY, kind);
}

fn encode_vec2_list(vertices: &[Vec2]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(vertices.len() * 2 * std::mem::size_of::<f32>());
    for vertex in vertices {
        bytes.extend_from_slice(&vertex.x.to_ne_bytes());
        bytes.extend_from_slice(&vertex.y.to_ne_bytes());
    }
    bytes
}

fn decode_vec2_list(bytes: &[u8]) -> Vec<Vec2> {
    bytes
        .chunks_exact(2 * std::mem::size_of::<f32>())
        .map(|chunk| {
            let x = f32::from_ne_bytes(chunk[0..4].try_into().unwrap_or([0; 4]));
            let y = f32::from_ne_bytes(chunk[4..8].try_into().unwrap_or([0; 4]));
            Vec2::new(x, y)
        })
        .collect()
}

fn trigger_mode_2d_from_ffi(value: u8) -> Result<QueryTriggerMode2D, StatusCode> {
    match value {
        0 => Ok(QueryTriggerMode2D::UseGlobal),
        1 => Ok(QueryTriggerMode2D::Ignore),
        2 => Ok(QueryTriggerMode2D::Collide),
        3 => invalid_ffi("QueryTriggerMode.Only is not supported by 2D physics queries"),
        _ => invalid_ffi("invalid QueryTriggerMode2D"),
    }
}

fn validate_query_2d(query: FfiPhysicsQuery2D) -> Result<(), StatusCode> {
    trigger_mode_2d_from_ffi(query.trigger_mode).map(|_| ())
}

fn query_from_ffi(_world: &World, query: FfiPhysicsQuery2D) -> Result<PhysicsQuery2D, StatusCode> {
    let layers = if query.layer_mask == u32::MAX {
        None
    } else {
        Some(query.layer_mask)
    };
    let trigger_mode = trigger_mode_2d_from_ffi(query.trigger_mode)?;
    let ignore = if query.has_ignore != 0 {
        Some(Entity::from(FfiEntity(query.ignore_entity)))
    } else {
        None
    };
    Ok(PhysicsQuery2D {
        layers,
        trigger_mode,
        ignore,
    })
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

// The `Rigidbody2D` get/set, force/torque application, linear/angular
// velocity get/set, and wake-up FFI live in `acacia-scripting-ffi`
// (`src/ffi/rigidbody_2d.rs`) alongside the 3D rigidbody FFI so they share
// the `DomainCommand` deferral path. See that module for the deferral
// surface.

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
        if let Some(kind) = pending_collider_2d_kind(e) {
            unsafe { *out = kind };
            return StatusCode::Ok;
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
        if let Some(props) = script_commands::overlay_get_value(e, COLLIDER_2D_PROPS_KEY) {
            unsafe { *out = props };
            return StatusCode::Ok;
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
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            script_commands::overlay_record_value(e, COLLIDER_2D_PROPS_KEY, ffi);
            script_commands::push_world_command(move |world| {
                if world.is_alive(e) {
                    let prev = world.get_component::<ColliderProps2D>(e).copied();
                    world.add_component(e, collider_props_from_ffi(ffi, prev));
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
        if let Some(kind) = pending_collider_2d_kind(e) {
            if kind == COLLIDER_2D_TYPE_CIRCLE {
                if let Some(data) = script_commands::overlay_get_value(e, COLLIDER_2D_CIRCLE_KEY) {
                    unsafe { *out = data };
                    return StatusCode::Ok;
                }
            }
            set_last_error("collider is not a Circle");
            return StatusCode::ComponentNotFound;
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
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            defer_collider_2d_kind(e, COLLIDER_2D_TYPE_CIRCLE);
            script_commands::overlay_record_value(e, COLLIDER_2D_CIRCLE_KEY, ffi);
            script_commands::push_world_command(move |world| {
                if world.is_alive(e) {
                    world.add_component(e, Collider2D::Circle { radius: ffi.radius });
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
        if let Some(kind) = pending_collider_2d_kind(e) {
            if kind == COLLIDER_2D_TYPE_BOX {
                if let Some(data) = script_commands::overlay_get_value(e, COLLIDER_2D_BOX_KEY) {
                    unsafe { *out = data };
                    return StatusCode::Ok;
                }
            }
            set_last_error("collider is not a Box");
            return StatusCode::ComponentNotFound;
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
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            defer_collider_2d_kind(e, COLLIDER_2D_TYPE_BOX);
            script_commands::overlay_record_value(e, COLLIDER_2D_BOX_KEY, ffi);
            script_commands::push_world_command(move |world| {
                if world.is_alive(e) {
                    world.add_component(
                        e,
                        Collider2D::Box {
                            half_extents: vec2_from_ffi(ffi.half_extents),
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
        if let Some(kind) = pending_collider_2d_kind(e) {
            if kind == COLLIDER_2D_TYPE_CAPSULE {
                if let Some(data) = script_commands::overlay_get_value(e, COLLIDER_2D_CAPSULE_KEY) {
                    unsafe { *out = data };
                    return StatusCode::Ok;
                }
            }
            set_last_error("collider is not a Capsule");
            return StatusCode::ComponentNotFound;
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
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            defer_collider_2d_kind(e, COLLIDER_2D_TYPE_CAPSULE);
            script_commands::overlay_record_value(e, COLLIDER_2D_CAPSULE_KEY, ffi);
            script_commands::push_world_command(move |world| {
                if world.is_alive(e) {
                    world.add_component(
                        e,
                        Collider2D::Capsule {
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
    if script_commands::is_deferred() {
        let encoded = encode_vec2_list(&vertices);
        return match with_world(|world| {
            let e = Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            defer_collider_2d_kind(e, COLLIDER_2D_TYPE_POLYGON);
            script_commands::overlay_record_bytes(e, COLLIDER_2D_POLYGON_KEY, encoded);
            script_commands::push_world_command(move |world| {
                if world.is_alive(e) {
                    world.add_component(e, Collider2D::Polygon { vertices });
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
        if let Some(kind) = pending_collider_2d_kind(e) {
            if kind == COLLIDER_2D_TYPE_POLYGON {
                let count = script_commands::overlay_get_bytes(e, COLLIDER_2D_POLYGON_KEY)
                    .map(|bytes| bytes.len() / (2 * std::mem::size_of::<f32>()))
                    .unwrap_or(0);
                unsafe { *out_count = count as i32 };
                return StatusCode::Ok;
            }
            unsafe { *out_count = 0 };
            set_last_error("collider is not a Polygon");
            return StatusCode::ComponentNotFound;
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
        if let Some(kind) = pending_collider_2d_kind(e) {
            if kind != COLLIDER_2D_TYPE_POLYGON {
                return 0_usize;
            }
            let Some(bytes) = script_commands::overlay_get_bytes(e, COLLIDER_2D_POLYGON_KEY) else {
                return 0_usize;
            };
            let vertices = decode_vec2_list(&bytes);
            let count = vertices.len().min(cap);
            for (i, v) in vertices.iter().take(count).enumerate() {
                unsafe {
                    *out_buf.add(i * 2) = v.x;
                    *out_buf.add(i * 2 + 1) = v.y;
                }
            }
            return count;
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
        if let Some(kind) = pending_collider_2d_kind(e) {
            if kind == COLLIDER_2D_TYPE_EDGE {
                if let Some(data) = script_commands::overlay_get_value(e, COLLIDER_2D_EDGE_KEY) {
                    unsafe { *out = data };
                    return StatusCode::Ok;
                }
            }
            set_last_error("collider is not an Edge");
            return StatusCode::ComponentNotFound;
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
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            defer_collider_2d_kind(e, COLLIDER_2D_TYPE_EDGE);
            script_commands::overlay_record_value(e, COLLIDER_2D_EDGE_KEY, ffi);
            script_commands::push_world_command(move |world| {
                if world.is_alive(e) {
                    world.add_component(
                        e,
                        Collider2D::Edge {
                            a: vec2_from_ffi(ffi.a),
                            b: vec2_from_ffi(ffi.b),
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
        if let Some(layers) = script_commands::overlay_get_value(e, LAYERS_2D_KEY) {
            unsafe { *out = layers };
            return StatusCode::Ok;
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
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            script_commands::overlay_record_value(e, LAYERS_2D_KEY, ffi);
            script_commands::push_world_command(move |world| {
                if world.is_alive(e) {
                    world.add_component(e, Layers2D::from_bits(ffi.bits));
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
    let new_gravity = match vec2_from_ffi_checked(g, "2D gravity") {
        Ok(value) => value,
        Err(status) => return status,
    };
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
    let origin = match vec2_from_ffi_checked(origin, "ray origin") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    let direction = match nonzero_vec2_from_ffi_checked(direction, "ray direction") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    let max_dist = match require_non_negative(max_dist, "max distance") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    if validate_query_2d(query).is_err() {
        return FfiBool::FALSE;
    }
    let result = with_physics_world(world_id, |world, pw| {
        let q = match query_from_ffi(world, query) {
            Ok(value) => value,
            Err(_) => return None,
        };
        pw.raycast(origin, direction, max_dist, q)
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
    let origin = match vec2_from_ffi_checked(origin, "ray origin") {
        Ok(value) => value,
        Err(_) => return 0,
    };
    let direction = match nonzero_vec2_from_ffi_checked(direction, "ray direction") {
        Ok(value) => value,
        Err(_) => return 0,
    };
    let max_dist = match require_non_negative(max_dist, "max distance") {
        Ok(value) => value,
        Err(_) => return 0,
    };
    if validate_query_2d(query).is_err() {
        return 0;
    }
    if out_buf.is_null() || buf_len <= 0 {
        return 0;
    }
    let hits = with_physics_world(world_id, |world, pw| {
        let q = match query_from_ffi(world, query) {
            Ok(value) => value,
            Err(_) => return Vec::new(),
        };
        pw.raycast_all(origin, direction, max_dist, q)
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
    let origin = match vec2_from_ffi_checked(origin, "circlecast origin") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    if !angle.is_finite() {
        set_last_error("circlecast angle must be finite");
        return FfiBool::FALSE;
    }
    let radius = match require_positive(radius, "circlecast radius") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    let direction = match nonzero_vec2_from_ffi_checked(direction, "circlecast direction") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    let max_dist = match require_non_negative(max_dist, "max distance") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    if validate_query_2d(query).is_err() {
        return FfiBool::FALSE;
    }
    let result = with_physics_world(world_id, |world, pw| {
        let q = match query_from_ffi(world, query) {
            Ok(value) => value,
            Err(_) => return None,
        };
        pw.shapecast(
            QueryShape2D::Circle { radius },
            origin,
            angle,
            direction,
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
    let origin = match vec2_from_ffi_checked(origin, "boxcast origin") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    if !angle.is_finite() {
        set_last_error("boxcast angle must be finite");
        return FfiBool::FALSE;
    }
    let half_extents = match require_positive_vec2(half_extents, "boxcast half extents") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    let direction = match nonzero_vec2_from_ffi_checked(direction, "boxcast direction") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    let max_dist = match require_non_negative(max_dist, "max distance") {
        Ok(value) => value,
        Err(_) => return FfiBool::FALSE,
    };
    if validate_query_2d(query).is_err() {
        return FfiBool::FALSE;
    }
    let result = with_physics_world(world_id, |world, pw| {
        let q = match query_from_ffi(world, query) {
            Ok(value) => value,
            Err(_) => return None,
        };
        pw.shapecast(
            QueryShape2D::Box { half_extents },
            origin,
            angle,
            direction,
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
    let center = match vec2_from_ffi_checked(center, "circle center") {
        Ok(value) => value,
        Err(_) => return 0,
    };
    let radius = match require_positive(radius, "circle radius") {
        Ok(value) => value,
        Err(_) => return 0,
    };
    if validate_query_2d(query).is_err() {
        return 0;
    }
    if out_buf.is_null() || buf_len <= 0 {
        return 0;
    }
    let hits = with_physics_world(world_id, |world, pw| {
        let q = match query_from_ffi(world, query) {
            Ok(value) => value,
            Err(_) => return Vec::new(),
        };
        pw.overlap_circle(center, radius, q)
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
    let center = match vec2_from_ffi_checked(center, "box center") {
        Ok(value) => value,
        Err(_) => return 0,
    };
    if !angle.is_finite() {
        set_last_error("box angle must be finite");
        return 0;
    }
    let half_extents = match require_positive_vec2(half_extents, "box half extents") {
        Ok(value) => value,
        Err(_) => return 0,
    };
    if validate_query_2d(query).is_err() {
        return 0;
    }
    if out_buf.is_null() || buf_len <= 0 {
        return 0;
    }
    let hits = with_physics_world(world_id, |world, pw| {
        let q = match query_from_ffi(world, query) {
            Ok(value) => value,
            Err(_) => return Vec::new(),
        };
        pw.overlap_box(center, half_extents, angle, q)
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
    let point = match vec2_from_ffi_checked(point, "point") {
        Ok(value) => value,
        Err(_) => return 0,
    };
    if validate_query_2d(query).is_err() {
        return 0;
    }
    if out_buf.is_null() || buf_len <= 0 {
        return 0;
    }
    let hits = with_physics_world(world_id, |world, pw| {
        let q = match query_from_ffi(world, query) {
            Ok(value) => value,
            Err(_) => return Vec::new(),
        };
        pw.point_inside(point, q)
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

fn optional_break_threshold(value: f32, name: &str) -> Result<Option<f32>, StatusCode> {
    if value >= f32::MAX {
        Ok(None)
    } else {
        Ok(Some(require_positive(value, name)?))
    }
}

fn motor_from_ffi(ffi: FfiJoint2D) -> Result<Option<JointMotor2D>, StatusCode> {
    if ffi.has_motor == 0 {
        return Ok(None);
    }
    Ok(Some(JointMotor2D {
        stiffness: require_non_negative(ffi.stiffness, "2D joint motor stiffness")?,
        damping: require_non_negative(ffi.damping, "2D joint motor damping")?,
        max_force: require_positive(ffi.max_force, "2D joint motor max force")?,
        ..Default::default()
    }))
}

fn limits_from_ffi(ffi: FfiJoint2D) -> Result<Option<(f32, f32)>, StatusCode> {
    if ffi.has_limits == 0 {
        return Ok(None);
    }
    let min = require_finite(ffi.min_limit, "2D joint min limit")?;
    let max = require_finite(ffi.max_limit, "2D joint max limit")?;
    if min > max {
        return invalid_ffi("2D joint min limit must not exceed max limit");
    }
    Ok(Some((min, max)))
}

fn ffi_to_joint(ffi: FfiJoint2D) -> Result<Joint2D, StatusCode> {
    let anchor_a = Vec2::new(
        require_finite(ffi.anchor_a_x, "2D joint anchor A x")?,
        require_finite(ffi.anchor_a_y, "2D joint anchor A y")?,
    );
    let anchor_b = Vec2::new(
        require_finite(ffi.anchor_b_x, "2D joint anchor B x")?,
        require_finite(ffi.anchor_b_y, "2D joint anchor B y")?,
    );

    let joint_type = match ffi.joint_type {
        JOINT_TYPE_2D_FIXED => JointType2D::Fixed,
        JOINT_TYPE_2D_REVOLUTE => JointType2D::Revolute {
            limits: limits_from_ffi(ffi)?,
            motor: motor_from_ffi(ffi)?,
        },
        JOINT_TYPE_2D_PRISMATIC => JointType2D::Prismatic {
            axis: nonzero_vec2_from_ffi_checked(
                FfiVec2 {
                    x: ffi.axis_x,
                    y: ffi.axis_y,
                },
                "2D joint prismatic axis",
            )?,
            limits: limits_from_ffi(ffi)?,
            motor: motor_from_ffi(ffi)?,
        },
        JOINT_TYPE_2D_DISTANCE => JointType2D::Distance {
            max_distance: require_positive(ffi.max_limit, "2D distance joint max distance")?,
        },
        JOINT_TYPE_2D_SPRING => JointType2D::Spring {
            rest_length: require_positive(ffi.min_limit, "2D spring joint rest length")?,
            stiffness: require_non_negative(ffi.stiffness, "2D spring joint stiffness")?,
            damping: require_non_negative(ffi.damping, "2D spring joint damping")?,
        },
        _ => return invalid_ffi("invalid JointType2D"),
    };

    Ok(Joint2D {
        // body_a is the joint-owning entity in C# usage; the script-side
        // model is "the entity owning the Joint component is body_a, and
        // ConnectedBody (body_b) is what's exposed in the FFI struct". The
        // Rust set helper restores body_a from the live component when
        // updating, so the placeholder here is harmless.
        body_a: Entity::from(FfiEntity(0)),
        body_b: Entity::from(FfiEntity(ffi.connected_entity)),
        joint_type,
        anchor_a,
        anchor_b,
        break_force: optional_break_threshold(ffi.break_force, "2D joint break force")?,
        break_torque: optional_break_threshold(ffi.break_torque, "2D joint break torque")?,
        enable_collision: ffi.enable_collision != 0,
        broken: false,
    })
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
        if let Some(joint) = script_commands::overlay_get_value(e, JOINT_2D_KEY) {
            unsafe { *out = joint };
            return StatusCode::Ok;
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
    let joint_template = match ffi_to_joint(ffi) {
        Ok(joint) => joint,
        Err(status) => return status,
    };
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            script_commands::overlay_record_value(e, JOINT_2D_KEY, ffi);
            script_commands::push_world_command(move |world| {
                if world.is_alive(e) {
                    let mut new_joint = joint_template.clone();
                    new_joint.body_a = world
                        .get_component::<Joint2D>(e)
                        .map(|prev| prev.body_a)
                        .unwrap_or(e);
                    world.add_component(e, new_joint);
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
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let mut new_joint = joint_template;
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
pub extern "C" fn acacia_character_controller2d_move(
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
pub unsafe extern "C" fn acacia_character_controller2d_get_is_grounded(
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
pub unsafe extern "C" fn acacia_character_controller2d_get_ground_normal(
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
pub unsafe extern "C" fn acacia_character_controller2d_get_velocity(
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
pub extern "C" fn acacia_character_controller2d_set_skin_width(
    entity: FfiEntity,
    value: f32,
) -> StatusCode {
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if world.get_component::<CharacterController2D>(e).is_none() {
                set_last_error("entity has no CharacterController2D");
                return StatusCode::ComponentNotFound;
            }
            script_commands::push_world_command(move |world| {
                if let Some(cc) = world.get_component_mut::<CharacterController2D>(e) {
                    cc.skin_width = value;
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
pub extern "C" fn acacia_character_controller2d_set_slope_limit(
    entity: FfiEntity,
    value: f32,
) -> StatusCode {
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if world.get_component::<CharacterController2D>(e).is_none() {
                set_last_error("entity has no CharacterController2D");
                return StatusCode::ComponentNotFound;
            }
            script_commands::push_world_command(move |world| {
                if let Some(cc) = world.get_component_mut::<CharacterController2D>(e) {
                    cc.slope_limit = value;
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
pub extern "C" fn acacia_character_controller2d_set_step_height(
    entity: FfiEntity,
    value: f32,
) -> StatusCode {
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if world.get_component::<CharacterController2D>(e).is_none() {
                set_last_error("entity has no CharacterController2D");
                return StatusCode::ComponentNotFound;
            }
            script_commands::push_world_command(move |world| {
                if let Some(cc) = world.get_component_mut::<CharacterController2D>(e) {
                    cc.step_height = value;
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
    use crate::resources::ForceBuffer2D;
    use acacia_ecs::World;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use acacia_scripting_core::script_commands::{
        begin_script_overlay, clear_world_commands, end_script_overlay, enter_deferred,
        exit_deferred, flush_world_commands, take_commands,
    };

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<Rigidbody2D>("Rigidbody2D");
        world.register_component::<Collider2D>("Collider2D");
        world.register_component::<ColliderProps2D>("ColliderProps2D");
        world.register_component::<Layers2D>("Layers2D");
        world.register_component::<Joint2D>("Joint2D");
        world.register_component::<CharacterController2D>("CharacterController2D");
        world.insert_resource(ForceBuffer2D::default());
        world.insert_resource(PhysicsWorlds2D::default());
        world.insert_resource(CollisionMatrix2D::default());
        world.insert_resource(Physics2DConfig::default());
        world
    }

    fn reset_dispatch_state() {
        exit_deferred();
        end_script_overlay();
        let _ = take_commands();
        clear_world_commands();
    }

    fn query_2d() -> FfiPhysicsQuery2D {
        FfiPhysicsQuery2D {
            layer_mask: u32::MAX,
            trigger_mode: 0,
            has_ignore: 0,
            reserved0: 0,
            reserved1: 0,
            ignore_entity: 0,
        }
    }

    fn last_error() -> String {
        let mut buf = vec![0u8; 256];
        let len = unsafe {
            acacia_scripting_core::error_buffer::acacia_get_last_error(
                buf.as_mut_ptr(),
                buf.len() as i32,
            )
        };
        assert!(len > 0);
        String::from_utf8(buf[..len as usize - 1].to_vec()).unwrap()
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
        let zero = FfiVec2 { x: 0.0, y: 0.0 };
        let result = unsafe {
            acacia_physics_2d_raycast(0, zero, zero, 1.0, query_2d(), std::ptr::null_mut())
        };
        assert_eq!(result, FfiBool::FALSE);
    }

    #[test]
    fn invalid_query_2d_values_set_last_error_and_return_empty() {
        let zero = FfiVec2 { x: 0.0, y: 0.0 };
        let dir = FfiVec2 { x: 1.0, y: 0.0 };
        let mut hit = FfiRaycastHit2D {
            point: zero,
            normal: zero,
            distance: 0.0,
            _padding: 0,
            entity: 0,
        };

        acacia_scripting_core::error_buffer::acacia_clear_error();
        let mut invalid_query = query_2d();
        invalid_query.trigger_mode = 255;
        let result =
            unsafe { acacia_physics_2d_raycast(0, zero, dir, 1.0, invalid_query, &mut hit) };
        assert_eq!(result, FfiBool::FALSE);
        assert!(last_error().contains("invalid QueryTriggerMode2D"));

        acacia_scripting_core::error_buffer::acacia_clear_error();
        invalid_query = query_2d();
        invalid_query.trigger_mode = 3;
        let result =
            unsafe { acacia_physics_2d_raycast(0, zero, dir, 1.0, invalid_query, &mut hit) };
        assert_eq!(result, FfiBool::FALSE);
        assert!(last_error().contains("not supported"));

        acacia_scripting_core::error_buffer::acacia_clear_error();
        let result = unsafe {
            acacia_physics_2d_shapecast_circle(0, zero, 0.0, 0.0, dir, 1.0, query_2d(), &mut hit)
        };
        assert_eq!(result, FfiBool::FALSE);
        assert!(last_error().contains("circlecast radius"));

        acacia_scripting_core::error_buffer::acacia_clear_error();
        let count = unsafe {
            acacia_physics_2d_overlap_box(
                0,
                zero,
                0.0,
                FfiVec2 {
                    x: 1.0,
                    y: f32::NAN,
                },
                query_2d(),
                std::ptr::null_mut(),
                0,
            )
        };
        assert_eq!(count, 0);
        assert!(last_error().contains("box half extents"));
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

    #[test]
    fn deferred_box_collider_2d_reads_through_and_flushes() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e = Entity::from(entity);
        world.add_component(e, Collider2D::Circle { radius: 1.0 });

        enter_deferred();
        begin_script_overlay();

        let bx = FfiBoxCollider2D {
            half_extents: FfiVec2 { x: 3.0, y: 4.0 },
        };
        assert_eq!(
            unsafe { acacia_box_collider_2d_set(entity, &bx) },
            StatusCode::Ok
        );

        let mut disc = 0;
        assert_eq!(
            unsafe { acacia_collider_2d_get_type(entity, &mut disc) },
            StatusCode::Ok
        );
        assert_eq!(disc, COLLIDER_2D_TYPE_BOX);

        let mut out = FfiBoxCollider2D {
            half_extents: FfiVec2 { x: 0.0, y: 0.0 },
        };
        assert_eq!(
            unsafe { acacia_box_collider_2d_get(entity, &mut out) },
            StatusCode::Ok
        );
        assert_eq!(out.half_extents.x, 3.0);

        assert!(
            matches!(
                world.get_component::<Collider2D>(e),
                Some(Collider2D::Circle { .. })
            ),
            "deferred 2D collider write must not touch the live world before flush"
        );

        end_script_overlay();
        exit_deferred();
        flush_world_commands(&mut world);

        match world.get_component::<Collider2D>(e) {
            Some(Collider2D::Box { half_extents }) => assert_eq!(half_extents.x, 3.0),
            other => panic!("expected flushed 2D box collider, got {other:?}"),
        }

        reset_dispatch_state();
        clear_world_ptr();
    }

    #[test]
    fn deferred_layers_2d_reads_through_and_flushes() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e = Entity::from(entity);
        world.add_component(e, Layers2D::from_bits(1));

        enter_deferred();
        begin_script_overlay();

        let layers = FfiLayers2D { bits: 0x10 };
        assert_eq!(
            unsafe { acacia_entity_set_layers_2d(entity, &layers) },
            StatusCode::Ok
        );

        let mut out = FfiLayers2D { bits: 0 };
        assert_eq!(
            unsafe { acacia_entity_get_layers_2d(entity, &mut out) },
            StatusCode::Ok
        );
        assert_eq!(out.bits, 0x10);
        assert_eq!(world.get_component::<Layers2D>(e).unwrap().bits, 1);

        end_script_overlay();
        exit_deferred();
        flush_world_commands(&mut world);

        assert_eq!(world.get_component::<Layers2D>(e).unwrap().bits, 0x10);

        reset_dispatch_state();
        clear_world_ptr();
    }

    #[test]
    fn deferred_joint_2d_reads_through_and_flushes() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e = Entity::from(entity);
        world.add_component(
            e,
            Joint2D {
                body_a: e,
                body_b: Entity::from(FfiEntity(0)),
                joint_type: JointType2D::Distance { max_distance: 1.0 },
                anchor_a: Vec2::ZERO,
                anchor_b: Vec2::ZERO,
                break_force: None,
                break_torque: None,
                enable_collision: false,
                broken: false,
            },
        );

        enter_deferred();
        begin_script_overlay();

        let joint = FfiJoint2D {
            connected_entity: 0,
            joint_type: JOINT_TYPE_2D_DISTANCE,
            anchor_a_x: 0.0,
            anchor_a_y: 0.0,
            anchor_b_x: 0.0,
            anchor_b_y: 0.0,
            axis_x: 1.0,
            axis_y: 0.0,
            min_limit: 0.0,
            max_limit: 7.0,
            stiffness: 0.0,
            damping: 0.0,
            max_force: f32::MAX,
            break_force: f32::MAX,
            break_torque: f32::MAX,
            enable_collision: 0,
            has_limits: 0,
            has_motor: 0,
        };
        assert_eq!(
            unsafe { acacia_joint_2d_set(entity, &joint) },
            StatusCode::Ok
        );

        let mut out = joint;
        out.max_limit = 0.0;
        assert_eq!(
            unsafe { acacia_joint_2d_get(entity, &mut out) },
            StatusCode::Ok
        );
        assert_eq!(out.max_limit, 7.0);

        match world.get_component::<Joint2D>(e) {
            Some(Joint2D {
                joint_type: JointType2D::Distance { max_distance },
                ..
            }) => assert_eq!(*max_distance, 1.0),
            other => panic!("expected live 2D distance joint before flush, got {other:?}"),
        }

        end_script_overlay();
        exit_deferred();
        flush_world_commands(&mut world);

        match world.get_component::<Joint2D>(e) {
            Some(Joint2D {
                joint_type: JointType2D::Distance { max_distance },
                body_a,
                ..
            }) => {
                assert_eq!(*max_distance, 7.0);
                assert_eq!(*body_a, e);
            }
            other => panic!("expected flushed 2D distance joint, got {other:?}"),
        }

        reset_dispatch_state();
        clear_world_ptr();
    }

    #[test]
    fn joint_2d_set_rejects_invalid_ffi_values_before_world_lookup() {
        clear_world_ptr();
        let entity = FfiEntity(1);
        let mut joint = FfiJoint2D {
            connected_entity: 0,
            joint_type: JOINT_TYPE_2D_DISTANCE,
            anchor_a_x: 0.0,
            anchor_a_y: 0.0,
            anchor_b_x: 0.0,
            anchor_b_y: 0.0,
            axis_x: 1.0,
            axis_y: 0.0,
            min_limit: 0.0,
            max_limit: 7.0,
            stiffness: 0.0,
            damping: 0.0,
            max_force: f32::MAX,
            break_force: f32::MAX,
            break_torque: f32::MAX,
            enable_collision: 0,
            has_limits: 0,
            has_motor: 0,
        };

        joint.joint_type = 255;
        assert_eq!(
            unsafe { acacia_joint_2d_set(entity, &joint) },
            StatusCode::InvalidArgument
        );

        joint.joint_type = JOINT_TYPE_2D_PRISMATIC;
        joint.axis_x = 0.0;
        joint.axis_y = 0.0;
        assert_eq!(
            unsafe { acacia_joint_2d_set(entity, &joint) },
            StatusCode::InvalidArgument
        );
    }
}

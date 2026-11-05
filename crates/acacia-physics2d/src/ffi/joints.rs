use acacia_core::Entity;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode};
use glam::Vec2;

use crate::components::{Joint2D, JointMotor2D, JointType2D};

use super::types::{
    JOINT_2D_KEY, JOINT_TYPE_2D_DISTANCE, JOINT_TYPE_2D_FIXED, JOINT_TYPE_2D_PRISMATIC,
    JOINT_TYPE_2D_REVOLUTE, JOINT_TYPE_2D_SPRING, invalid_ffi, nonzero_vec2_from_ffi_checked,
    require_finite, require_non_negative, require_positive,
};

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
#[unsafe(no_mangle)]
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
                unsafe { *out = joint_to_ffi(&joint) };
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
#[unsafe(no_mangle)]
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
#[unsafe(no_mangle)]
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

#[cfg(feature = "internal-physics")]
use acacia_scripting_core::error_buffer::set_last_error;
#[cfg(any(
    feature = "acacia-input",
    feature = "internal-physics",
    feature = "acacia-animation",
))]
use acacia_scripting_core::*;

// --- ActionPhase ---

#[cfg(feature = "acacia-input")]
pub fn action_phase_to_ffi(p: acacia_input::ActionPhase) -> FfiActionPhase {
    match p {
        acacia_input::ActionPhase::Waiting => FfiActionPhase::WAITING,
        acacia_input::ActionPhase::Started => FfiActionPhase::STARTED,
        acacia_input::ActionPhase::Performed => FfiActionPhase::PERFORMED,
        acacia_input::ActionPhase::Canceled => FfiActionPhase::CANCELED,
    }
}

#[cfg(feature = "acacia-input")]
pub fn action_phase_from_ffi(p: FfiActionPhase) -> acacia_input::ActionPhase {
    match p {
        FfiActionPhase::STARTED => acacia_input::ActionPhase::Started,
        FfiActionPhase::PERFORMED => acacia_input::ActionPhase::Performed,
        FfiActionPhase::CANCELED => acacia_input::ActionPhase::Canceled,
        _ => acacia_input::ActionPhase::Waiting,
    }
}

// --- GamepadModel ---

#[cfg(feature = "acacia-input")]
pub fn gamepad_model_to_ffi(m: acacia_input::GamepadModel) -> FfiGamepadModel {
    match m {
        acacia_input::GamepadModel::Xbox => FfiGamepadModel::XBOX,
        acacia_input::GamepadModel::PlayStation => FfiGamepadModel::PLAY_STATION,
        acacia_input::GamepadModel::Switch => FfiGamepadModel::SWITCH,
        acacia_input::GamepadModel::Generic => FfiGamepadModel::GENERIC,
    }
}

#[cfg(feature = "acacia-input")]
pub fn gamepad_model_from_ffi(m: FfiGamepadModel) -> acacia_input::GamepadModel {
    match m {
        FfiGamepadModel::XBOX => acacia_input::GamepadModel::Xbox,
        FfiGamepadModel::PLAY_STATION => acacia_input::GamepadModel::PlayStation,
        FfiGamepadModel::SWITCH => acacia_input::GamepadModel::Switch,
        _ => acacia_input::GamepadModel::Generic,
    }
}

// --- ActionValue -> FFI value lanes ---

#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg(feature = "acacia-input")]
pub(crate) struct FfiActionValueParts {
    pub value_type: u8,
    pub values: [f32; 7],
    pub custom_type_id: u64,
    pub custom_schema_hash: u64,
    pub custom_actuated: u8,
    pub payload_len: i32,
}

#[cfg(feature = "acacia-input")]
pub(crate) fn action_value_to_ffi_parts(value: &acacia_input::ActionValue) -> FfiActionValueParts {
    match value {
        acacia_input::ActionValue::None => FfiActionValueParts {
            value_type: acacia_input::ActionValueType::None.ffi_kind(),
            values: [0.0; 7],
            custom_type_id: 0,
            custom_schema_hash: 0,
            custom_actuated: 0,
            payload_len: 0,
        },
        acacia_input::ActionValue::Bool(value) => FfiActionValueParts {
            value_type: acacia_input::ActionValueType::Button.ffi_kind(),
            values: [if *value { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            custom_type_id: 0,
            custom_schema_hash: 0,
            custom_actuated: 0,
            payload_len: 0,
        },
        acacia_input::ActionValue::Axis(value) => FfiActionValueParts {
            value_type: acacia_input::ActionValueType::Axis.ffi_kind(),
            values: [*value, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            custom_type_id: 0,
            custom_schema_hash: 0,
            custom_actuated: 0,
            payload_len: 0,
        },
        acacia_input::ActionValue::Vector2([x, y]) => FfiActionValueParts {
            value_type: acacia_input::ActionValueType::Vector2.ffi_kind(),
            values: [*x, *y, 0.0, 0.0, 0.0, 0.0, 0.0],
            custom_type_id: 0,
            custom_schema_hash: 0,
            custom_actuated: 0,
            payload_len: 0,
        },
        acacia_input::ActionValue::Vector3([x, y, z]) => FfiActionValueParts {
            value_type: acacia_input::ActionValueType::Vector3.ffi_kind(),
            values: [*x, *y, *z, 0.0, 0.0, 0.0, 0.0],
            custom_type_id: 0,
            custom_schema_hash: 0,
            custom_actuated: 0,
            payload_len: 0,
        },
        acacia_input::ActionValue::Quaternion([x, y, z, w]) => FfiActionValueParts {
            value_type: acacia_input::ActionValueType::Quaternion.ffi_kind(),
            values: [*x, *y, *z, *w, 0.0, 0.0, 0.0],
            custom_type_id: 0,
            custom_schema_hash: 0,
            custom_actuated: 0,
            payload_len: 0,
        },
        acacia_input::ActionValue::Pose { position, rotation } => FfiActionValueParts {
            value_type: acacia_input::ActionValueType::Pose.ffi_kind(),
            values: [
                position[0],
                position[1],
                position[2],
                rotation[0],
                rotation[1],
                rotation[2],
                rotation[3],
            ],
            custom_type_id: 0,
            custom_schema_hash: 0,
            custom_actuated: 0,
            payload_len: 0,
        },
        acacia_input::ActionValue::Custom {
            type_id,
            schema_hash,
            actuated,
            actuation_amount: _,
            bytes,
        } => FfiActionValueParts {
            value_type: 255,
            values: [0.0; 7],
            custom_type_id: *type_id,
            custom_schema_hash: *schema_hash,
            custom_actuated: u8::from(*actuated),
            payload_len: i32::try_from(bytes.len()).unwrap_or(i32::MAX),
        },
    }
}

// --- BodyType ---

#[cfg(feature = "internal-physics")]
pub fn body_type_to_ffi(bt: acacia_physics::BodyType) -> FfiBodyType {
    match bt {
        acacia_physics::BodyType::Dynamic => FfiBodyType::DYNAMIC,
        acacia_physics::BodyType::Kinematic => FfiBodyType::KINEMATIC,
        acacia_physics::BodyType::Static => FfiBodyType::STATIC,
    }
}

#[cfg(feature = "internal-physics")]
fn invalid_conversion<T>(message: &str) -> Result<T, StatusCode> {
    set_last_error(message);
    Err(StatusCode::InvalidArgument)
}

#[cfg(feature = "acacia-physics3d")]
fn require_non_negative(value: f32, name: &str) -> Result<f32, StatusCode> {
    if !value.is_finite() || value < 0.0 {
        return invalid_conversion(&format!("{name} must be finite and non-negative"));
    }
    Ok(value)
}

#[cfg(feature = "acacia-physics3d")]
fn require_positive(value: f32, name: &str) -> Result<f32, StatusCode> {
    if !value.is_finite() || value <= 0.0 {
        return invalid_conversion(&format!("{name} must be finite and greater than zero"));
    }
    Ok(value)
}

#[cfg(feature = "internal-physics")]
pub fn body_type_from_ffi(bt: FfiBodyType) -> Result<acacia_physics::BodyType, StatusCode> {
    match bt {
        FfiBodyType::DYNAMIC => Ok(acacia_physics::BodyType::Dynamic),
        FfiBodyType::KINEMATIC => Ok(acacia_physics::BodyType::Kinematic),
        FfiBodyType::STATIC => Ok(acacia_physics::BodyType::Static),
        _ => invalid_conversion("invalid BodyType"),
    }
}

// --- Rigidbody3D ---

#[cfg(feature = "acacia-physics3d")]
pub fn rigidbody_to_ffi(rb: acacia_physics::Rigidbody3D) -> FfiRigidbody3D {
    let (has_mass_override, mass_override) = match rb.mass_override {
        Some(m) => (1u8, m),
        None => (0u8, 0.0),
    };
    FfiRigidbody3D {
        gravity_scale: rb.gravity_scale,
        linear_damping: rb.linear_damping,
        angular_damping: rb.angular_damping,
        mass_override,
        freeze_rotation: FfiBVec3 {
            x: rb.freeze_rotation.x as u8,
            y: rb.freeze_rotation.y as u8,
            z: rb.freeze_rotation.z as u8,
        },
        freeze_position: FfiBVec3 {
            x: rb.freeze_position.x as u8,
            y: rb.freeze_position.y as u8,
            z: rb.freeze_position.z as u8,
        },
        body_type: body_type_to_ffi(rb.body_type),
        ccd_enabled: rb.ccd_enabled as u8,
        has_mass_override,
    }
}

#[cfg(feature = "acacia-physics3d")]
pub fn rigidbody_from_ffi(ffi: FfiRigidbody3D) -> Result<acacia_physics::Rigidbody3D, StatusCode> {
    Ok(acacia_physics::Rigidbody3D {
        gravity_scale: require_non_negative(ffi.gravity_scale, "rigidbody gravity scale")?,
        linear_damping: require_non_negative(ffi.linear_damping, "rigidbody linear damping")?,
        angular_damping: require_non_negative(ffi.angular_damping, "rigidbody angular damping")?,
        mass_override: if ffi.has_mass_override != 0 {
            Some(require_positive(
                ffi.mass_override,
                "rigidbody mass override",
            )?)
        } else {
            None
        },
        freeze_rotation: glam::BVec3::new(
            ffi.freeze_rotation.x != 0,
            ffi.freeze_rotation.y != 0,
            ffi.freeze_rotation.z != 0,
        ),
        freeze_position: glam::BVec3::new(
            ffi.freeze_position.x != 0,
            ffi.freeze_position.y != 0,
            ffi.freeze_position.z != 0,
        ),
        body_type: body_type_from_ffi(ffi.body_type)?,
        ccd_enabled: ffi.ccd_enabled != 0,
    })
}

// --- ActionIntent -> FfiIntentEntry ---

#[cfg(feature = "acacia-input")]
pub fn intent_to_ffi_entry(i: &acacia_input::ActionIntent) -> FfiIntentEntry {
    let value = action_value_to_ffi_parts(&i.value);
    FfiIntentEntry {
        action_id: i.action_id.0 as u64 + 1,
        phase: action_phase_to_ffi(i.phase),
        value_type: value.value_type,
        value_f0: value.values[0],
        value_f1: value.values[1],
        value_f2: value.values[2],
        value_f3: value.values[3],
        value_f4: value.values[4],
        value_f5: value.values[5],
        value_f6: value.values[6],
        custom_type_id: value.custom_type_id,
        custom_schema_hash: value.custom_schema_hash,
        custom_actuated: value.custom_actuated,
        payload_offset: -1,
        payload_len: value.payload_len,
        timestamp: i.timestamp,
        frame: i.frame,
        consumed: i.consumed,
    }
}

// --- RootMotionMode ---

#[cfg(feature = "acacia-animation")]
pub fn root_motion_mode_to_ffi(
    mode: acacia_animation::root_motion::RootMotionMode,
) -> FfiRootMotionMode {
    match mode {
        acacia_animation::root_motion::RootMotionMode::None => FfiRootMotionMode::NONE,
        acacia_animation::root_motion::RootMotionMode::Transform => FfiRootMotionMode::TRANSFORM,
        acacia_animation::root_motion::RootMotionMode::Physics => FfiRootMotionMode::PHYSICS,
        acacia_animation::root_motion::RootMotionMode::Script => FfiRootMotionMode::SCRIPT,
    }
}

#[cfg(feature = "acacia-animation")]
pub fn root_motion_mode_from_ffi(
    mode: FfiRootMotionMode,
) -> acacia_animation::root_motion::RootMotionMode {
    match mode {
        FfiRootMotionMode::TRANSFORM => acacia_animation::root_motion::RootMotionMode::Transform,
        FfiRootMotionMode::PHYSICS => acacia_animation::root_motion::RootMotionMode::Physics,
        FfiRootMotionMode::SCRIPT => acacia_animation::root_motion::RootMotionMode::Script,
        _ => acacia_animation::root_motion::RootMotionMode::None,
    }
}

// --- RootMotionDelta ---

#[cfg(feature = "acacia-animation")]
pub fn root_motion_delta_to_ffi(
    delta: acacia_animation::root_motion::RootMotionDelta,
) -> FfiRootMotionDelta {
    FfiRootMotionDelta {
        translation: delta.translation,
        rotation: delta.rotation,
    }
}

// --- ActionIntent -> FfiActionEvent ---

#[cfg(feature = "acacia-input")]
pub fn intent_to_ffi_event(i: &acacia_input::ActionIntent) -> FfiActionEvent {
    let value = action_value_to_ffi_parts(&i.value);
    FfiActionEvent {
        action_id: i.action_id.0 as u64 + 1,
        phase: action_phase_to_ffi(i.phase),
        value_type: value.value_type,
        value_f0: value.values[0],
        value_f1: value.values[1],
        value_f2: value.values[2],
        value_f3: value.values[3],
        value_f4: value.values[4],
        value_f5: value.values[5],
        value_f6: value.values[6],
        custom_type_id: value.custom_type_id,
        custom_schema_hash: value.custom_schema_hash,
        custom_actuated: value.custom_actuated,
        payload_offset: -1,
        payload_len: value.payload_len,
        timestamp: i.timestamp,
        frame: i.frame,
    }
}

#[cfg(all(test, feature = "acacia-input"))]
mod tests {
    use super::*;

    #[test]
    fn action_phase_round_trip() {
        for phase in [
            acacia_input::ActionPhase::Waiting,
            acacia_input::ActionPhase::Started,
            acacia_input::ActionPhase::Performed,
            acacia_input::ActionPhase::Canceled,
        ] {
            let ffi = action_phase_to_ffi(phase);
            let back = action_phase_from_ffi(ffi);
            assert_eq!(phase, back);
        }
    }

    #[test]
    fn gamepad_model_round_trip() {
        for model in [
            acacia_input::GamepadModel::Xbox,
            acacia_input::GamepadModel::PlayStation,
            acacia_input::GamepadModel::Switch,
            acacia_input::GamepadModel::Generic,
        ] {
            let ffi = gamepad_model_to_ffi(model);
            let back = gamepad_model_from_ffi(ffi);
            assert_eq!(model, back);
        }
    }

    #[test]
    #[cfg(feature = "internal-physics")]
    fn body_type_round_trip() {
        for bt in [
            acacia_physics::BodyType::Dynamic,
            acacia_physics::BodyType::Kinematic,
            acacia_physics::BodyType::Static,
        ] {
            let ffi = body_type_to_ffi(bt);
            let back = body_type_from_ffi(ffi).unwrap();
            assert_eq!(bt, back);
        }
    }

    #[test]
    #[cfg(feature = "internal-physics")]
    fn body_type_rejects_invalid_ffi_value() {
        assert_eq!(
            body_type_from_ffi(FfiBodyType(255)).unwrap_err(),
            StatusCode::InvalidArgument
        );
    }

    #[test]
    #[cfg(feature = "acacia-physics3d")]
    fn rigidbody_round_trip() {
        let rb = acacia_physics::Rigidbody3D {
            body_type: acacia_physics::BodyType::Kinematic,
            gravity_scale: 2.5,
            linear_damping: 0.1,
            angular_damping: 0.05,
            freeze_rotation: glam::BVec3::new(true, false, true),
            freeze_position: glam::BVec3::new(false, true, false),
            ccd_enabled: true,
            mass_override: Some(42.0),
        };
        let ffi = rigidbody_to_ffi(rb);
        let back = rigidbody_from_ffi(ffi).unwrap();
        assert_eq!(rb, back);
    }

    #[test]
    #[cfg(feature = "acacia-physics3d")]
    fn rigidbody_no_mass_override_round_trip() {
        let rb = acacia_physics::Rigidbody3D {
            mass_override: None,
            ..Default::default()
        };
        let ffi = rigidbody_to_ffi(rb);
        assert_eq!(ffi.has_mass_override, 0);
        let back = rigidbody_from_ffi(ffi).unwrap();
        assert_eq!(back.mass_override, None);
    }

    #[test]
    #[cfg(feature = "acacia-physics3d")]
    fn rigidbody_rejects_invalid_ffi_values() {
        let mut ffi = rigidbody_to_ffi(acacia_physics::Rigidbody3D::default());
        ffi.gravity_scale = f32::NAN;
        assert_eq!(
            rigidbody_from_ffi(ffi).unwrap_err(),
            StatusCode::InvalidArgument
        );

        ffi = rigidbody_to_ffi(acacia_physics::Rigidbody3D::default());
        ffi.has_mass_override = 1;
        ffi.mass_override = 0.0;
        assert_eq!(
            rigidbody_from_ffi(ffi).unwrap_err(),
            StatusCode::InvalidArgument
        );

        ffi = rigidbody_to_ffi(acacia_physics::Rigidbody3D::default());
        ffi.body_type = FfiBodyType(255);
        assert_eq!(
            rigidbody_from_ffi(ffi).unwrap_err(),
            StatusCode::InvalidArgument
        );
    }

    #[test]
    #[cfg(feature = "acacia-animation")]
    fn root_motion_mode_round_trip() {
        use acacia_animation::root_motion::RootMotionMode;
        for mode in [
            RootMotionMode::None,
            RootMotionMode::Transform,
            RootMotionMode::Physics,
            RootMotionMode::Script,
        ] {
            let ffi = root_motion_mode_to_ffi(mode);
            let back = root_motion_mode_from_ffi(ffi);
            assert_eq!(mode, back);
        }
    }
}

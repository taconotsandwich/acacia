use super::*;
use acacia_core::{Quaternion, Vector2, Vector3};

#[test]
fn action_value_default_is_none() {
    assert_eq!(InputValue::default(), InputValue::None);
}

#[test]
fn action_value_as_bool() {
    assert!(!InputValue::None.as_bool());
    assert!(!InputValue::Bool(false).as_bool());
    assert!(InputValue::Bool(true).as_bool());

    assert!(!InputValue::Axis(0.0).as_bool());
    assert!(InputValue::Axis(1.0).as_bool());
    assert!(InputValue::Axis(-0.5).as_bool());

    assert!(!InputValue::Vector2(Vector2::ZERO).as_bool());
    assert!(InputValue::Vector2(Vector2::new(1.0, 0.0)).as_bool());
    assert!(InputValue::Vector2(Vector2::new(0.0, 1.0)).as_bool());
    assert!(InputValue::Vector2(Vector2::new(1.0, 1.0)).as_bool());

    assert!(!InputValue::Vector3(Vector3::ZERO).as_bool());
    assert!(InputValue::Vector3(Vector3::new(0.0, 0.0, 1.0)).as_bool());

    assert!(!InputValue::Quaternion(Quaternion::IDENTITY).as_bool());
    assert!(InputValue::Quaternion(Quaternion::new(0.0, 0.0, 1.0, 0.0)).as_bool());

    assert!(
        !InputValue::Pose {
            position: Vector3::ZERO,
            rotation: Quaternion::IDENTITY,
        }
        .as_bool()
    );
    assert!(
        InputValue::Pose {
            position: Vector3::new(1.0, 0.0, 0.0),
            rotation: Quaternion::IDENTITY,
        }
        .as_bool()
    );

    assert!(!InputValue::custom(42, 99, []).as_bool());
    assert!(InputValue::custom(42, 99, [1, 2, 3]).as_bool());
}

#[test]
fn action_value_as_f32() {
    assert_eq!(InputValue::None.as_f32(), 0.0);
    assert_eq!(InputValue::Bool(false).as_f32(), 0.0);
    assert_eq!(InputValue::Bool(true).as_f32(), 1.0);

    assert_eq!(InputValue::Axis(0.5).as_f32(), 0.5);
    assert_eq!(InputValue::Axis(-1.0).as_f32(), -1.0);

    let mag = InputValue::Vector2(Vector2::new(3.0, 4.0)).as_f32();
    assert!((mag - 5.0).abs() < 1e-6, "expected 5.0, got {mag}");

    assert_eq!(InputValue::Vector2(Vector2::ZERO).as_f32(), 0.0);
    assert_eq!(InputValue::Vector3(Vector3::new(2.0, 3.0, 6.0)).as_f32(), 7.0);
    assert_eq!(InputValue::custom(42, 99, []).as_f32(), 0.0);
    assert_eq!(InputValue::custom(42, 99, [1, 2, 3]).as_f32(), 1.0);
    assert_eq!(
        InputValue::custom_with_actuation(42, 99, true, 0.75, [1, 2, 3]).as_f32(),
        0.75
    );
    assert_eq!(InputValue::Quaternion(Quaternion::IDENTITY).as_f32(), 0.0);
    assert_eq!(
        InputValue::Pose {
            position: Vector3::new(1.0, 2.0, 3.0),
            rotation: Quaternion::IDENTITY,
        }
        .as_f32(),
        0.0
    );
}

#[test]
fn action_value_as_vec2() {
    assert_eq!(InputValue::None.as_vec2(), Vector2::ZERO);
    assert_eq!(InputValue::Bool(false).as_vec2(), Vector2::ZERO);
    assert_eq!(InputValue::Bool(true).as_vec2(), Vector2::new(1.0, 0.0));

    assert_eq!(InputValue::Axis(0.7).as_vec2(), Vector2::new(0.7, 0.0));
    assert_eq!(InputValue::Axis(-1.0).as_vec2(), Vector2::new(-1.0, 0.0));

    assert_eq!(
        InputValue::Vector2(Vector2::new(2.0, 3.0)).as_vec2(),
        Vector2::new(2.0, 3.0)
    );
    assert_eq!(
        InputValue::Vector3(Vector3::new(2.0, 3.0, 4.0)).as_vec2(),
        Vector2::new(2.0, 3.0)
    );
    assert_eq!(InputValue::custom(42, 99, [1, 2, 3]).as_vec2(), Vector2::ZERO);
}

#[test]
fn custom_value_type_id_matches_xxh64_prefix_contract() {
    let expected = xxhash_rust::xxh64::xxh64(b"Acacia.InputValueType:HandJoint", 0);
    assert_eq!(custom_value_type_id("HandJoint"), expected);
    assert_eq!(InputValueKind::Custom("HandJoint".to_string()).type_id(), expected);
}

#[test]
fn custom_value_schema_hash_includes_name_and_fields() {
    let expected = xxhash_rust::xxh64::xxh64(
        b"Acacia.InputValueSchema:HandJoint\0Position:Vector3\0Rotation:Quaternion",
        0,
    );
    assert_eq!(
        custom_value_schema_hash("HandJoint", [("Position", "Vector3"), ("Rotation", "Quaternion")]),
        expected
    );
}

#[test]
fn custom_schema_presence_actuates_zero_byte_payload() {
    let schema = CustomValueSchema {
        name: "Marker".to_string(),
        type_id: custom_value_type_id("Marker"),
        schema_hash: custom_value_schema_hash("Marker", std::iter::empty::<(&str, &str)>()),
        payload_size: 0,
        fields: Vec::new(),
        actuation: CustomValueActuation::Presence,
    };

    assert!(schema.value([]).as_bool());
    assert!(!InputValue::custom(schema.type_id, schema.schema_hash, []).as_bool());
}

#[test]
fn custom_schema_field_actuation_uses_editor_declared_field() {
    let schema = CustomValueSchema {
        name: "HandJoint".to_string(),
        type_id: custom_value_type_id("HandJoint"),
        schema_hash: custom_value_schema_hash("HandJoint", [("Tracked", "bool")]),
        payload_size: 1,
        fields: vec![CustomValueFieldSchema {
            name: "Tracked".to_string(),
            field_type: "bool".to_string(),
            offset: 0,
            size: 1,
        }],
        actuation: CustomValueActuation::Field {
            name: "Tracked".to_string(),
            mode: CustomValueActuationMode::BoolEquals(true),
        },
    };

    assert!(schema.value([1]).as_bool());
    assert!(!schema.value([0]).as_bool());
}

#[test]
fn custom_schema_threshold_actuation_uses_absolute_scalar_value() {
    let schema = CustomValueSchema {
        name: "Grip".to_string(),
        type_id: custom_value_type_id("Grip"),
        schema_hash: custom_value_schema_hash("Grip", [("Pressure", "float")]),
        payload_size: 4,
        fields: vec![CustomValueFieldSchema {
            name: "Pressure".to_string(),
            field_type: "float".to_string(),
            offset: 0,
            size: 4,
        }],
        actuation: CustomValueActuation::Field {
            name: "Pressure".to_string(),
            mode: CustomValueActuationMode::Threshold(0.5),
        },
    };

    let below = schema.value(0.49f32.to_le_bytes());
    assert!(!below.as_bool());
    assert_eq!(below.as_f32(), 0.49);
    assert!(schema.value(0.5f32.to_le_bytes()).as_bool());
    assert!(schema.value((-0.75f32).to_le_bytes()).as_bool());
}

#[test]
fn custom_schema_threshold_actuation_uses_vector_magnitude() {
    let schema = CustomValueSchema {
        name: "HandVelocity".to_string(),
        type_id: custom_value_type_id("HandVelocity"),
        schema_hash: custom_value_schema_hash("HandVelocity", [("Velocity", "Vector3")]),
        payload_size: 12,
        fields: vec![CustomValueFieldSchema {
            name: "Velocity".to_string(),
            field_type: "Vector3".to_string(),
            offset: 0,
            size: 12,
        }],
        actuation: CustomValueActuation::Field {
            name: "Velocity".to_string(),
            mode: CustomValueActuationMode::Threshold(0.5),
        },
    };

    let mut below = Vec::new();
    for value in [0.3f32, 0.3, 0.0] {
        below.extend_from_slice(&value.to_le_bytes());
    }
    let mut at_threshold = Vec::new();
    for value in [0.3f32, 0.4, 0.0] {
        at_threshold.extend_from_slice(&value.to_le_bytes());
    }

    assert!(!schema.value(below).as_bool());
    assert!(schema.value(at_threshold).as_bool());
}

#[test]
fn custom_schema_threshold_actuation_uses_quaternion_angle() {
    let schema = CustomValueSchema {
        name: "HandRotation".to_string(),
        type_id: custom_value_type_id("HandRotation"),
        schema_hash: custom_value_schema_hash("HandRotation", [("Rotation", "Quaternion")]),
        payload_size: 16,
        fields: vec![CustomValueFieldSchema {
            name: "Rotation".to_string(),
            field_type: "Quaternion".to_string(),
            offset: 0,
            size: 16,
        }],
        actuation: CustomValueActuation::Field {
            name: "Rotation".to_string(),
            mode: CustomValueActuationMode::Threshold(0.1),
        },
    };

    let mut identity = Vec::new();
    for value in [0.0f32, 0.0, 0.0, 1.0] {
        identity.extend_from_slice(&value.to_le_bytes());
    }
    let mut half_turn = Vec::new();
    for value in [0.0f32, 0.0, 1.0, 0.0] {
        half_turn.extend_from_slice(&value.to_le_bytes());
    }

    assert!(!schema.value(identity).as_bool());
    assert!(schema.value(half_turn).as_bool());
}

#[test]
fn action_phase_equality() {
    assert_eq!(ActionPhase::Waiting, ActionPhase::Waiting);
    assert_ne!(ActionPhase::Started, ActionPhase::Performed);
    assert_ne!(ActionPhase::Canceled, ActionPhase::Waiting);
}

#[test]
fn action_type_equality() {
    assert_eq!(ActionType::Button, ActionType::Button);
    assert_ne!(ActionType::Axis, ActionType::Vector2);
}

#[test]
fn action_type_passthrough_is_distinct() {
    assert_eq!(ActionType::PassThrough, ActionType::PassThrough);
    assert_ne!(ActionType::PassThrough, ActionType::Button);
    assert_ne!(ActionType::PassThrough, ActionType::Axis);
    assert_ne!(ActionType::PassThrough, ActionType::Vector2);
}

#[test]
fn non_default_actuation_quaternion_angle_custom_payload_and_binding_kind() {
    let bool_schema = CustomValueSchema {
        name: "BoolFlag".to_string(),
        type_id: custom_value_type_id("BoolFlag"),
        schema_hash: custom_value_schema_hash("BoolFlag", [("Flag", "bool")]),
        payload_size: 1,
        fields: vec![CustomValueFieldSchema {
            name: "Flag".to_string(),
            field_type: "bool".to_string(),
            offset: 0,
            size: 1,
        }],
        actuation: CustomValueActuation::Field {
            name: "Flag".to_string(),
            mode: CustomValueActuationMode::NonDefault,
        },
    };
    let on = bool_schema.value([1]);
    let off = bool_schema.value([0]);
    assert!(on.as_bool());
    assert_eq!(on.as_f32(), 1.0);
    assert!(!off.as_bool());
    assert_eq!(off.as_f32(), 0.0);

    let vec3_schema = CustomValueSchema {
        name: "Vec3NonDef".to_string(),
        type_id: custom_value_type_id("Vec3NonDef"),
        schema_hash: custom_value_schema_hash("Vec3NonDef", [("Pos", "Vector3")]),
        payload_size: 12,
        fields: vec![CustomValueFieldSchema {
            name: "Pos".to_string(),
            field_type: "Vector3".to_string(),
            offset: 0,
            size: 12,
        }],
        actuation: CustomValueActuation::Field {
            name: "Pos".to_string(),
            mode: CustomValueActuationMode::NonDefault,
        },
    };
    let zero_v3: Vec<u8> = [0.0f32, 0.0, 0.0].into_iter().flat_map(f32::to_le_bytes).collect();
    let x_v3: Vec<u8> = [1.0f32, 0.0, 0.0].into_iter().flat_map(f32::to_le_bytes).collect();
    assert!(!vec3_schema.value(zero_v3).as_bool());
    assert!(vec3_schema.value(x_v3).as_bool());

    let quat_schema = CustomValueSchema {
        name: "QuatNonDef".to_string(),
        type_id: custom_value_type_id("QuatNonDef"),
        schema_hash: custom_value_schema_hash("QuatNonDef", [("Rot", "Quaternion")]),
        payload_size: 16,
        fields: vec![CustomValueFieldSchema {
            name: "Rot".to_string(),
            field_type: "Quaternion".to_string(),
            offset: 0,
            size: 16,
        }],
        actuation: CustomValueActuation::Field {
            name: "Rot".to_string(),
            mode: CustomValueActuationMode::NonDefault,
        },
    };
    let z_turn: Vec<u8> = [0.0f32, 0.0, 1.0, 0.0].into_iter().flat_map(f32::to_le_bytes).collect();
    assert!(quat_schema.value(z_turn).as_bool());

    let x_rot: Vec<u8> = [0.6f32, 0.0, 0.0, 0.8].into_iter().flat_map(f32::to_le_bytes).collect();
    let expected_angle = 2.0 * 0.8f32.acos();
    assert!((quat_schema.value(x_rot).as_f32() - expected_angle).abs() < 1e-4);

    assert!(InputValue::Quaternion(Quaternion::new(0.0, 0.0, 0.0, 0.0)).as_bool());
    let custom = InputValue::custom(11, 22, [1, 2, 3]);
    assert_eq!(custom.custom_payload(), Some((11, 22, &[1, 2, 3][..])));
    assert_eq!(InputValue::None.custom_payload(), None);

    assert_eq!(InputControlBindingKind::None.ffi_kind(), 0);
    assert_eq!(InputControlBindingKind::Button.ffi_kind(), 1);
    assert_eq!(InputControlBindingKind::Axis.ffi_kind(), 2);
    assert_eq!(InputControlBindingKind::Vector2.ffi_kind(), 3);
}

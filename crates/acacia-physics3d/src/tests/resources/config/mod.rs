use super::*;

#[test]
fn config_defaults() {
    let config = PhysicsConfig3D::default();
    assert_eq!(config.gravity, Vec3::new(0.0, -9.81, 0.0));
    assert_eq!(config.fixed_timestep, DEFAULT_FIXED_DELTA_SECS);
    assert_eq!(config.velocity_iterations, 4);
    assert_eq!(config.position_iterations, 1);
    assert!((config.linear_sleep_threshold - 0.01).abs() < f32::EPSILON);
    assert!((config.angular_sleep_threshold - 0.01).abs() < f32::EPSILON);
    assert!((config.sleep_time_threshold - 2.0).abs() < f32::EPSILON);
    assert!(config.ccd_enabled);
    assert!(config.queries_hit_triggers);
    assert!(config.validate().is_ok());
}

#[test]
fn invalid_ranges_are_rejected() {
    for config in [
        PhysicsConfig3D {
            fixed_timestep: 0.0,
            ..PhysicsConfig3D::default()
        },
        PhysicsConfig3D {
            velocity_iterations: 0,
            ..PhysicsConfig3D::default()
        },
        PhysicsConfig3D {
            position_iterations: 100,
            ..PhysicsConfig3D::default()
        },
        PhysicsConfig3D {
            linear_sleep_threshold: -1.0,
            ..PhysicsConfig3D::default()
        },
        PhysicsConfig3D {
            angular_sleep_threshold: -0.5,
            ..PhysicsConfig3D::default()
        },
        PhysicsConfig3D {
            max_velocity: f32::INFINITY,
            ..PhysicsConfig3D::default()
        },
    ] {
        assert!(config.validate().is_err());
    }
}

#[test]
fn malformed_present_fields_are_rejected() {
    let mut wrong_gravity = Table::new();
    wrong_gravity.insert(
        "gravity".to_string(),
        Value::Array(vec![Value::Float(0.0), Value::Float(-9.81)]),
    );
    assert!(PhysicsConfig3D::from_value_table(&wrong_gravity).is_err());

    let mut wrong_timestep = Table::new();
    wrong_timestep.insert(
        "fixed_timestep".to_string(),
        Value::String("fast".to_string()),
    );
    assert!(PhysicsConfig3D::from_value_table(&wrong_timestep).is_err());

    let mut negative_iterations = Table::new();
    negative_iterations.insert("velocity_iterations".to_string(), Value::Integer(-1));
    assert!(PhysicsConfig3D::from_value_table(&negative_iterations).is_err());

    let mut wrong_ccd = Table::new();
    wrong_ccd.insert("ccd_enabled".to_string(), Value::String("yes".to_string()));
    assert!(PhysicsConfig3D::from_value_table(&wrong_ccd).is_err());

    let mut unknown_field = Table::new();
    unknown_field.insert("removed_timestep".to_string(), Value::Float(0.01));
    assert!(PhysicsConfig3D::from_value_table(&unknown_field).is_err());
}

#[test]
fn missing_fields_use_exact_defaults() {
    assert_eq!(
        PhysicsConfig3D::from_value_table(&Table::new()).unwrap(),
        PhysicsConfig3D::default()
    );
}

#[test]
fn config_serde_round_trip() {
    let config = PhysicsConfig3D {
        gravity: Vec3::new(0.0, -20.0, 0.0),
        fixed_timestep: 1.0 / 120.0,
        velocity_iterations: 8,
        position_iterations: 2,
        max_velocity: 200.0,
        linear_sleep_threshold: 0.2,
        angular_sleep_threshold: 0.2,
        sleep_time_threshold: 3.0,
        ccd_enabled: false,
        queries_hit_triggers: false,
    };
    let json = serde_json::to_string(&config).unwrap();
    let deserialized: PhysicsConfig3D = serde_json::from_str(&json).unwrap();
    assert_eq!(config, deserialized);
}

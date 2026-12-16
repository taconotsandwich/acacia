use super::*;

#[test]
fn config_defaults() {
    let c = PhysicsSettings2D::default();
    assert_eq!(c.gravity, Vec2::new(0.0, -9.81));
    assert_eq!(c.fixed_timestep, DEFAULT_FIXED_DELTA_SECS);
    assert_eq!(c.simulation_mode, SimulationMode2D::FixedUpdate);
    assert!(c.validate().is_ok());
}

#[test]
fn invalid_ranges_are_rejected() {
    for config in [
        PhysicsSettings2D {
            fixed_timestep: 1e-10,
            ..PhysicsSettings2D::default()
        },
        PhysicsSettings2D {
            fixed_timestep: 10.0,
            ..PhysicsSettings2D::default()
        },
        PhysicsSettings2D {
            velocity_iterations: 0,
            ..PhysicsSettings2D::default()
        },
        PhysicsSettings2D {
            position_iterations: 65,
            ..PhysicsSettings2D::default()
        },
    ] {
        assert!(config.validate().is_err());
    }
}

#[test]
fn malformed_present_fields_are_rejected() {
    let mut wrong_gravity = Table::new();
    wrong_gravity.insert("gravity".into(), Value::Array(vec![Value::Float(0.0)]));
    assert!(PhysicsSettings2D::from_value_table(&wrong_gravity).is_err());

    let mut wrong_timestep = Table::new();
    wrong_timestep.insert("fixed_timestep".into(), Value::String("fast".into()));
    assert!(PhysicsSettings2D::from_value_table(&wrong_timestep).is_err());

    let mut negative_iterations = Table::new();
    negative_iterations.insert("velocity_iterations".into(), Value::Integer(-1));
    assert!(PhysicsSettings2D::from_value_table(&negative_iterations).is_err());

    let mut wrong_mode = Table::new();
    wrong_mode.insert("simulation_mode".into(), Value::Boolean(true));
    assert!(PhysicsSettings2D::from_value_table(&wrong_mode).is_err());

    let mut unknown_field = Table::new();
    unknown_field.insert("removed_timestep".into(), Value::Float(0.01));
    assert!(PhysicsSettings2D::from_value_table(&unknown_field).is_err());
}

#[test]
fn missing_fields_use_exact_defaults() {
    assert_eq!(
        PhysicsSettings2D::from_value_table(&Table::new()).unwrap(),
        PhysicsSettings2D::default()
    );
}

#[test]
fn toml_round_trip() {
    let c = PhysicsSettings2D {
        gravity: Vec2::new(1.0, -5.0),
        fixed_timestep: 1.0 / 120.0,
        simulation_mode: SimulationMode2D::Script,
        velocity_iterations: 8,
        position_iterations: 2,
    };
    let table = c.to_value_table().unwrap();
    let back = PhysicsSettings2D::from_value_table(&table).unwrap();
    assert_eq!(c, back);
}

#[test]
fn toml_unknown_simulation_mode_errors() {
    let mut table = Table::new();
    table.insert("simulation_mode".into(), Value::String("bogus".into()));
    let r = PhysicsSettings2D::from_value_table(&table);
    assert!(r.is_err());
}

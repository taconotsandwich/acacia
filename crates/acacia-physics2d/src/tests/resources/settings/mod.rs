use super::*;

#[test]
fn config_defaults() {
    let c = PhysicsSettings2D::default();
    assert_eq!(c.gravity, Vector2::new(0.0, -9.81));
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
        gravity: Vector2::new(1.0, -5.0),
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

#[test]
fn applying_settings_syncs_default_world_gravity_without_touching_other_worlds() {
    use std::sync::Arc;

    use acacia_ecs::World;

    use crate::components::WorldId2D;
    use crate::engine::gravity_2d;
    use crate::resources::PhysicsWorlds2D;
    use crate::test_support::TestBackend;

    let mut world = World::new();
    let mut worlds = PhysicsWorlds2D::from_backend_factory(
        Arc::new(|_| Box::new(TestBackend::default())),
        PhysicsSettings2D::default().gravity,
    );
    worlds.get_or_default(WorldId2D(0));
    worlds.get_or_default(WorldId2D(1)).gravity = Vector2::new(2.0, -1.0);
    world.insert_resource(worlds);
    world.insert_resource(PhysicsSettings2D::default());

    let applied = PhysicsSettings2D {
        gravity: Vector2::new(0.0, -3.0),
        ..PhysicsSettings2D::default()
    };
    let apply = applied.prepare_apply(&world).expect("valid settings prepare");
    apply(&mut world);

    let worlds = world.resource::<PhysicsWorlds2D>();
    let settings = world.resource::<PhysicsSettings2D>();
    assert_eq!(settings.gravity, Vector2::new(0.0, -3.0));
    assert_eq!(worlds.default_gravity, Vector2::new(0.0, -3.0));
    assert_eq!(
        gravity_2d(Some(&worlds), Some(&settings), WorldId2D(0)),
        Some(Vector2::new(0.0, -3.0)),
        "default world 0 reads back the applied settings gravity before any physics step"
    );
    assert_eq!(
        gravity_2d(Some(&worlds), Some(&settings), WorldId2D(1)),
        Some(Vector2::new(2.0, -1.0)),
        "existing non-default worlds keep their own gravity"
    );
    drop(worlds);
    drop(settings);

    // Later lazily created worlds inherit the updated default_gravity.
    let created = world
        .resource_mut::<PhysicsWorlds2D>()
        .get_or_default(WorldId2D(2))
        .gravity;
    assert_eq!(created, Vector2::new(0.0, -3.0));

    // Invalid settings are rejected before mutating PhysicsWorlds2D or PhysicsSettings2D.
    let invalid = PhysicsSettings2D {
        gravity: Vector2::new(f32::NAN, -1.0),
        ..PhysicsSettings2D::default()
    };
    assert!(invalid.prepare_apply(&world).is_err());
    assert_eq!(world.resource::<PhysicsSettings2D>().gravity, Vector2::new(0.0, -3.0));
    assert_eq!(
        world.resource::<PhysicsWorlds2D>().default_gravity,
        Vector2::new(0.0, -3.0)
    );
}

#[test]
fn applying_settings_before_world_zero_exists_updates_default_gravity_without_minting_backend() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use acacia_ecs::World;

    use crate::components::WorldId2D;
    use crate::engine::gravity_2d;
    use crate::resources::PhysicsWorlds2D;
    use crate::test_support::TestBackend;

    let minted = Arc::new(AtomicUsize::new(0));
    let minted_in_factory = Arc::clone(&minted);
    let mut world = World::new();
    world.insert_resource(PhysicsWorlds2D::from_backend_factory(
        Arc::new(move |_| {
            minted_in_factory.fetch_add(1, Ordering::Relaxed);
            Box::new(TestBackend::default())
        }),
        PhysicsSettings2D::default().gravity,
    ));

    let applied = PhysicsSettings2D {
        gravity: Vector2::new(1.5, -4.0),
        ..PhysicsSettings2D::default()
    };
    applied.prepare_apply(&world).expect("valid settings")(&mut world);

    assert_eq!(
        minted.load(Ordering::Relaxed),
        0,
        "applying settings must not mint a backend"
    );
    let worlds = world.resource::<PhysicsWorlds2D>();
    let settings = world.resource::<PhysicsSettings2D>();
    assert!(!worlds.contains(WorldId2D(0)));
    assert_eq!(worlds.default_gravity, Vector2::new(1.5, -4.0));
    assert_eq!(
        gravity_2d(Some(&worlds), Some(&settings), WorldId2D(0)),
        Some(Vector2::new(1.5, -4.0))
    );
}

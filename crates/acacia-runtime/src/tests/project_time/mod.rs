use crate::RuntimeConfig;
use acacia_app::DefaultPlugins;

use super::*;

#[cfg(feature = "acacia-physics2d")]
#[test]
fn authored_2d_physics_rate_configures_the_canonical_clock() {
    let dir = tempfile::tempdir().unwrap();
    let settings_dir = acacia_app::SettingsScope::Project.directory(dir.path(), None).unwrap();
    std::fs::create_dir_all(&settings_dir).unwrap();
    std::fs::write(
        settings_dir.join("physics2d.acaciadata"),
        "fixed_timestep = 0.008333333\n",
    )
    .unwrap();

    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    app.register_settings::<acacia_physics2d::PhysicsSettings2D>();
    acacia_app::load_all_settings(&mut app.world, dir.path(), acacia_app::UnownedProjectSettings::Reject);
    let config = RuntimeConfig {
        engine_packages: vec!["acacia-physics2d".to_string()],
        ..RuntimeConfig::default()
    };

    configure_fixed_timestep(&mut app, &config.engine_packages).unwrap();

    assert_eq!(
        app.world.resource::<acacia_ecs::FixedTimestep>().fixed_delta_secs,
        app.world
            .resource::<acacia_physics2d::PhysicsSettings2D>()
            .fixed_timestep
    );
}

#[cfg(feature = "acacia-physics3d")]
#[test]
fn authored_3d_physics_rate_configures_the_canonical_clock() {
    let dir = tempfile::tempdir().unwrap();
    let settings_dir = acacia_app::SettingsScope::Project.directory(dir.path(), None).unwrap();
    std::fs::create_dir_all(&settings_dir).unwrap();
    std::fs::write(
        settings_dir.join("physics3d.acaciadata"),
        "fixed_timestep = 0.008333333\n",
    )
    .unwrap();

    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    app.register_settings::<acacia_physics3d::PhysicsSettings3D>();
    acacia_app::load_all_settings(&mut app.world, dir.path(), acacia_app::UnownedProjectSettings::Reject);
    let config = RuntimeConfig {
        engine_packages: vec!["acacia-physics3d".to_string()],
        ..RuntimeConfig::default()
    };

    configure_fixed_timestep(&mut app, &config.engine_packages).unwrap();

    assert_eq!(
        app.world.resource::<acacia_ecs::FixedTimestep>().fixed_delta_secs,
        app.world
            .resource::<acacia_physics3d::PhysicsSettings3D>()
            .fixed_timestep
    );
}

#[cfg(feature = "acacia-physics3d")]
#[test]
fn invalid_3d_physics_rate_names_the_real_settings_file() {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    app.world.insert_resource(acacia_physics3d::PhysicsSettings3D {
        fixed_timestep: 0.2,
        ..Default::default()
    });
    let config = RuntimeConfig {
        engine_packages: vec!["acacia-physics3d".to_string()],
        ..RuntimeConfig::default()
    };

    let error = configure_fixed_timestep(&mut app, &config.engine_packages).unwrap_err();

    assert_eq!(error, FixedTimestepConfigError::OutOfRange { settings: "physics3d" });
    assert_eq!(
        error.to_string(),
        "settings/project/physics3d.acaciadata fixed_timestep must be finite and within 0.00001..=0.1 seconds"
    );
}

#[cfg(all(feature = "acacia-physics2d", feature = "acacia-physics3d"))]
#[test]
fn conflicting_physics_rates_are_rejected() {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    let physics2d = acacia_physics2d::PhysicsSettings2D {
        fixed_timestep: 1.0 / 120.0,
        ..Default::default()
    };
    app.world.insert_resource(physics2d);
    let physics3d = acacia_physics3d::PhysicsSettings3D {
        fixed_timestep: 1.0 / 60.0,
        ..Default::default()
    };
    app.world.insert_resource(physics3d);
    let config = RuntimeConfig {
        engine_packages: vec!["acacia-physics2d".to_string(), "acacia-physics3d".to_string()],
        ..RuntimeConfig::default()
    };

    let error = configure_fixed_timestep(&mut app, &config.engine_packages).unwrap_err();

    assert_eq!(
        error,
        FixedTimestepConfigError::Mismatched {
            first_name: "physics2d",
            first_value: 1.0 / 120.0,
            second_name: "physics3d",
            second_value: 1.0 / 60.0,
        }
    );
}

use acacia_app::App;

use crate::RuntimeConfig;

pub(crate) fn configure_fixed_timestep(
    app: &mut App,
    config: &RuntimeConfig,
) -> Result<(), String> {
    if app
        .world
        .get_resource::<acacia_ecs::FixedTimestep>()
        .is_none()
    {
        return Ok(());
    }

    #[cfg(any(feature = "acacia-physics2d", feature = "acacia-physics3d"))]
    let mut configured: Vec<(&'static str, f32)> = Vec::with_capacity(2);
    #[cfg(not(any(feature = "acacia-physics2d", feature = "acacia-physics3d")))]
    let configured: Vec<(&'static str, f32)> = Vec::new();
    #[cfg(not(any(feature = "acacia-physics2d", feature = "acacia-physics3d")))]
    let _ = config;

    #[cfg(feature = "acacia-physics2d")]
    if config.has_package("acacia-physics2d") {
        if let Some(physics) = app
            .world
            .get_resource::<acacia_physics2d::PhysicsConfig2D>()
        {
            configured.push(("physics2d", physics.fixed_timestep));
        }
    }

    #[cfg(feature = "acacia-physics3d")]
    if config.has_package("acacia-physics3d") {
        if let Some(physics) = app
            .world
            .get_resource::<acacia_physics3d::PhysicsConfig3D>()
        {
            configured.push(("physics", physics.fixed_timestep));
        }
    }

    let Some(&(first_name, fixed_delta_secs)) = configured.first() else {
        return Ok(());
    };
    if !fixed_delta_secs.is_finite() || !(1.0e-5..=0.1).contains(&fixed_delta_secs) {
        return Err(format!(
            "settings/project/{first_name}.acaciadata fixed_timestep must be finite and within 0.00001..=0.1 seconds"
        ));
    }
    for &(name, candidate) in configured.iter().skip(1) {
        if !candidate.is_finite() || !(1.0e-5..=0.1).contains(&candidate) {
            return Err(format!(
                "settings/project/{name}.acaciadata fixed_timestep must be finite and within 0.00001..=0.1 seconds"
            ));
        }
        if (candidate - fixed_delta_secs).abs() > f32::EPSILON {
            return Err(format!(
                "physics packages must share one fixed_timestep: {first_name} uses {fixed_delta_secs}, {name} uses {candidate}"
            ));
        }
    }

    app.world
        .resource_mut::<acacia_ecs::FixedTimestep>()
        .fixed_delta_secs = fixed_delta_secs;
    Ok(())
}

#[cfg(all(test, any(feature = "acacia-physics2d", feature = "acacia-physics3d")))]
mod tests {
    use acacia_app::DefaultPlugins;

    use super::*;

    #[cfg(feature = "acacia-physics2d")]
    #[test]
    fn authored_2d_physics_rate_configures_the_canonical_clock() {
        let dir = tempfile::tempdir().unwrap();
        let settings_dir = acacia_app::SettingsScope::Project.directory(dir.path());
        std::fs::create_dir_all(&settings_dir).unwrap();
        std::fs::write(
            settings_dir.join("physics2d.acaciadata"),
            "fixed_timestep = 0.008333333\n",
        )
        .unwrap();

        let mut app = App::new();
        app.add_plugins(DefaultPlugins);
        app.register_settings::<acacia_physics2d::PhysicsConfig2D>();
        acacia_app::load_all_settings(&mut app.world, dir.path());
        let config = RuntimeConfig {
            engine_packages: vec!["acacia-physics2d".to_string()],
            ..RuntimeConfig::default()
        };

        configure_fixed_timestep(&mut app, &config).unwrap();

        assert_eq!(
            app.world
                .resource::<acacia_ecs::FixedTimestep>()
                .fixed_delta_secs,
            app.world
                .resource::<acacia_physics2d::PhysicsConfig2D>()
                .fixed_timestep
        );
    }

    #[cfg(feature = "acacia-physics3d")]
    #[test]
    fn authored_3d_physics_rate_configures_the_canonical_clock() {
        let dir = tempfile::tempdir().unwrap();
        let settings_dir = acacia_app::SettingsScope::Project.directory(dir.path());
        std::fs::create_dir_all(&settings_dir).unwrap();
        std::fs::write(
            settings_dir.join("physics.acaciadata"),
            "fixed_timestep = 0.008333333\n",
        )
        .unwrap();

        let mut app = App::new();
        app.add_plugins(DefaultPlugins);
        app.register_settings::<acacia_physics3d::PhysicsConfig3D>();
        acacia_app::load_all_settings(&mut app.world, dir.path());
        let config = RuntimeConfig {
            engine_packages: vec!["acacia-physics3d".to_string()],
            ..RuntimeConfig::default()
        };

        configure_fixed_timestep(&mut app, &config).unwrap();

        assert_eq!(
            app.world
                .resource::<acacia_ecs::FixedTimestep>()
                .fixed_delta_secs,
            app.world
                .resource::<acacia_physics3d::PhysicsConfig3D>()
                .fixed_timestep
        );
    }

    #[cfg(feature = "acacia-physics3d")]
    #[test]
    fn invalid_3d_physics_rate_names_the_real_settings_file() {
        let mut app = App::new();
        app.add_plugins(DefaultPlugins);
        app.world
            .insert_resource(acacia_physics3d::PhysicsConfig3D {
                fixed_timestep: 0.2,
                ..Default::default()
            });
        let config = RuntimeConfig {
            engine_packages: vec!["acacia-physics3d".to_string()],
            ..RuntimeConfig::default()
        };

        let error = configure_fixed_timestep(&mut app, &config).unwrap_err();

        assert_eq!(
            error,
            "settings/project/physics.acaciadata fixed_timestep must be finite and within 0.00001..=0.1 seconds"
        );
    }

    #[cfg(all(feature = "acacia-physics2d", feature = "acacia-physics3d"))]
    #[test]
    fn conflicting_physics_rates_are_rejected() {
        let mut app = App::new();
        app.add_plugins(DefaultPlugins);
        let physics2d = acacia_physics2d::PhysicsConfig2D {
            fixed_timestep: 1.0 / 120.0,
            ..Default::default()
        };
        app.world.insert_resource(physics2d);
        let physics3d = acacia_physics3d::PhysicsConfig3D {
            fixed_timestep: 1.0 / 60.0,
            ..Default::default()
        };
        app.world.insert_resource(physics3d);
        let config = RuntimeConfig {
            engine_packages: vec![
                "acacia-physics2d".to_string(),
                "acacia-physics3d".to_string(),
            ],
            ..RuntimeConfig::default()
        };

        let error = configure_fixed_timestep(&mut app, &config).unwrap_err();

        assert!(error.contains("must share one fixed_timestep"));
    }
}

use acacia_app::App;

/// Error configuring the schedule's fixed timestep from physics project settings.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum FixedTimestepConfigError {
    #[error("settings/project/{settings}.acaciadata fixed_timestep must be finite and within 0.00001..=0.1 seconds")]
    OutOfRange { settings: &'static str },
    #[error(
        "physics packages must share one fixed_timestep: {first_name} uses {first_value}, {second_name} uses {second_value}"
    )]
    Mismatched {
        first_name: &'static str,
        first_value: f32,
        second_name: &'static str,
        second_value: f32,
    },
}

/// Apply the selected physics packages' authored rate to the schedule clock.
#[cfg(any(feature = "acacia-physics2d", feature = "acacia-physics3d"))]
pub fn configure_fixed_timestep(app: &mut App, engine_packages: &[String]) -> Result<(), FixedTimestepConfigError> {
    if app.world.get_resource::<acacia_ecs::FixedTimestep>().is_none() {
        return Ok(());
    }

    let mut configured: Vec<(&'static str, f32)> = Vec::with_capacity(2);

    #[cfg(feature = "acacia-physics2d")]
    if engine_packages.iter().any(|name| name == "acacia-physics2d")
        && let Some(physics) = app.world.get_resource::<acacia_physics2d::PhysicsSettings2D>()
    {
        configured.push(("physics2d", physics.fixed_timestep));
    }

    #[cfg(feature = "acacia-physics3d")]
    if engine_packages.iter().any(|name| name == "acacia-physics3d")
        && let Some(physics) = app.world.get_resource::<acacia_physics3d::PhysicsSettings3D>()
    {
        configured.push(("physics3d", physics.fixed_timestep));
    }

    let Some(&(first_name, fixed_delta_secs)) = configured.first() else {
        return Ok(());
    };
    if !fixed_delta_secs.is_finite() || !(1.0e-5..=0.1).contains(&fixed_delta_secs) {
        return Err(FixedTimestepConfigError::OutOfRange { settings: first_name });
    }
    for &(name, candidate) in configured.iter().skip(1) {
        if !candidate.is_finite() || !(1.0e-5..=0.1).contains(&candidate) {
            return Err(FixedTimestepConfigError::OutOfRange { settings: name });
        }
        if (candidate - fixed_delta_secs).abs() > f32::EPSILON {
            return Err(FixedTimestepConfigError::Mismatched {
                first_name,
                first_value: fixed_delta_secs,
                second_name: name,
                second_value: candidate,
            });
        }
    }

    app.world.resource_mut::<acacia_ecs::FixedTimestep>().fixed_delta_secs = fixed_delta_secs;
    Ok(())
}

/// Apply the selected physics packages' authored rate to the schedule clock.
#[cfg(not(any(feature = "acacia-physics2d", feature = "acacia-physics3d")))]
pub fn configure_fixed_timestep(_app: &mut App, _engine_packages: &[String]) -> Result<(), FixedTimestepConfigError> {
    Ok(())
}

#[cfg(all(test, any(feature = "acacia-physics2d", feature = "acacia-physics3d")))]
#[path = "tests/project_time/mod.rs"]
mod tests;

/// Install a controlled schedule clock after project settings have been loaded.
pub fn apply_controlled_clock(
    app: &mut App,
    clock: acacia_app::ControlledClock,
) -> Result<(), acacia_app::ControlledClockError> {
    clock.validate()?;
    if let Some(fixed_delta_secs) = clock.fixed_delta_secs {
        #[cfg(feature = "acacia-physics3d")]
        if let Some(config) = app.world.get_resource_mut::<acacia_physics3d::PhysicsSettings3D>() {
            config.fixed_timestep = fixed_delta_secs;
        }
        #[cfg(feature = "acacia-physics2d")]
        if let Some(config) = app.world.get_resource_mut::<acacia_physics2d::PhysicsSettings2D>() {
            config.fixed_timestep = fixed_delta_secs;
        }
        let _ = fixed_delta_secs;
    }
    clock.install(app)
}

use acacia_app::App;

/// Apply the selected physics packages' authored rate to the schedule clock.
pub fn configure_fixed_timestep(app: &mut App, engine_packages: &[String]) -> Result<(), String> {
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
    let _ = engine_packages;

    #[cfg(feature = "acacia-physics2d")]
    if engine_packages
        .iter()
        .any(|name| name == "acacia-physics2d")
    {
        if let Some(physics) = app
            .world
            .get_resource::<acacia_physics2d::PhysicsConfig2D>()
        {
            configured.push(("physics2d", physics.fixed_timestep));
        }
    }

    #[cfg(feature = "acacia-physics3d")]
    if engine_packages
        .iter()
        .any(|name| name == "acacia-physics3d")
    {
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
#[path = "tests/project_time/mod.rs"]
mod tests;

/// Install a controlled schedule clock after project settings have been loaded.
pub fn apply_controlled_clock(
    app: &mut App,
    clock: acacia_app::ControlledClock,
) -> Result<(), String> {
    clock.validate()?;
    if let Some(fixed_delta_secs) = clock.fixed_delta_secs {
        #[cfg(feature = "acacia-physics3d")]
        if let Some(config) = app
            .world
            .get_resource_mut::<acacia_physics3d::PhysicsConfig3D>()
        {
            config.fixed_timestep = fixed_delta_secs;
        }
        #[cfg(feature = "acacia-physics2d")]
        if let Some(config) = app
            .world
            .get_resource_mut::<acacia_physics2d::PhysicsConfig2D>()
        {
            config.fixed_timestep = fixed_delta_secs;
        }
        let _ = fixed_delta_secs;
    }
    clock.install(app)
}

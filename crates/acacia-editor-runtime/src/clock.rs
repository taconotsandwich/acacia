use acacia_app::App;
pub use acacia_app::ControlledClock;
use acacia_editor_play::PlayError;
use std::path::Path;

pub(super) fn install(app: &mut App, clock: ControlledClock, project_root: &Path) -> Result<(), PlayError> {
    acacia_runtime::apply_controlled_clock(app, clock).map_err(|error| PlayError::backend(error.to_string()))?;
    if clock.fixed_delta_secs.is_none() {
        super::project_config::configure_fixed_timestep(app, project_root)?;
    }
    Ok(())
}

pub(super) fn advance(app: &mut App, clock: ControlledClock) {
    clock.advance(app);
}

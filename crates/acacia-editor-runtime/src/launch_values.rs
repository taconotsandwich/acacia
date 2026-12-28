//! The launch values of a session, strongest first as in a built player: what
//! Play gives this game, the environment of its process, `[launch]` of its
//! project. A build packs the last for its player; Play has no packed game,
//! so each start reads them from <name>.acaprj.
//!
//! A value can be a secret, so an error names its key only.

use std::ffi::OsString;

use acacia_app::engine::{LaunchKey, LaunchValuesState};
use acacia_app::{LaunchValueError, LaunchValues};
use acacia_ecs::World;
use acacia_editor_play::{PlayError, PlayLaunchValue, PlaySessionStart};

use super::project_config;

/// The values of the session `start` asks for, in a process whose environment
/// is `vars`.
pub(super) fn of_session(
    start: &PlaySessionStart<'_>,
    vars: impl IntoIterator<Item = (OsString, OsString)>,
) -> Result<LaunchValues, PlayError> {
    // Given values take the place of a player's command line, whose first
    // argument is the program.
    let mut arguments = vec![OsString::from("play")];
    for given in start.launch_values {
        let key = LaunchKey::new(&given.key).map_err(refused)?;
        arguments.push(format!("--set={key}={}", given.value).into());
    }
    let mut values = acacia_runtime::launch_values(vars, arguments).map_err(refused)?;
    let defaults = project_config::launch_defaults(start.project_root)?
        .into_iter()
        .map(|(key, value)| Ok((LaunchKey::new(&key).map_err(refused)?, value)))
        .collect::<Result<Vec<_>, PlayError>>()?;
    LaunchValuesState::of_mut(&mut values).set_all_if_unset(defaults);
    Ok(values)
}

fn refused(error: LaunchValueError) -> PlayError {
    PlayError::backend(error.to_string())
}

/// The values the game published since the last call, in publish order, as the
/// editor takes them.
pub(super) fn take_published(world: &mut World) -> Vec<PlayLaunchValue> {
    LaunchValuesState::take_published(world)
        .into_iter()
        .map(|published| PlayLaunchValue::new(published.key.as_str(), published.value))
        .collect()
}

#[cfg(test)]
#[path = "tests/launch_values.rs"]
mod tests;

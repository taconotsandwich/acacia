use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
};

use acacia_app::App;
use acacia_ecs::FixedTimestep;
use acacia_editor_play::{PlayError, PlayModeBackend, PlayStepResult};
use acacia_editor_runtime::{ControlledClock, RuntimePlayBackend};
use acacia_node::NodeFile;
use acacia_paths::AcaciaPaths;

use super::{
    InstalledAdapterReport, InstalledClockControl, InstalledRandomnessControl,
    installation::fixed_timestep_seconds,
};
use crate::linked_packages::LINKED_PACKAGES;
use crate::{ClockControl, RandomnessControl, ScenarioAdapter};

/// The real direct runtime-play boundary for one acceptance scenario.
///
/// Construction installs the reviewed clock control and verifies it through
/// the backend's public readback before the adapter can enter play mode.
#[derive(Debug)]
pub struct RuntimePlayAdapter {
    backend: RuntimePlayBackend,
    filesystem_root: PathBuf,
    user_data_root: PathBuf,
}

impl RuntimePlayAdapter {
    pub(in crate::scenario) fn install(
        clock: ClockControl,
        randomness: RandomnessControl,
        filesystem_root: &Path,
        scenario_root: &Path,
    ) -> Result<Self, String> {
        if let RandomnessControl::Seed(seed) = randomness {
            return Err(format!(
                "runtime-play has no random-seed control or seed readback; reviewed seed `{seed}` \
                 requires a real consuming adapter"
            ));
        }
        if !filesystem_root.is_dir() {
            return Err(format!(
                "runtime-play filesystem root {} is not an installed scenario directory",
                filesystem_root.display()
            ));
        }
        if !scenario_root.is_dir() || !filesystem_root.starts_with(scenario_root) {
            return Err(format!(
                "runtime-play scenario root {} does not own project root {}",
                scenario_root.display(),
                filesystem_root.display()
            ));
        }
        let user_data_root = scenario_root.join("user");
        if user_data_root.starts_with(filesystem_root) {
            return Err(format!(
                "runtime-play user-data root {} must not be inside authored project root {}",
                user_data_root.display(),
                filesystem_root.display()
            ));
        }
        let mut backend = RuntimePlayBackend::new(LINKED_PACKAGES)
            .with_user_paths(AcaciaPaths::from_root(&user_data_root));
        match clock {
            ClockControl::None => {}
            ClockControl::Fixed(timestep) => {
                let seconds = fixed_timestep_seconds(timestep)?;
                backend
                    .set_controlled_clock(ControlledClock {
                        frame_delta_secs: seconds,
                        fixed_delta_secs: Some(seconds),
                    })
                    .map_err(|error| {
                        format!("install runtime-play timestep `{timestep}`: {error}")
                    })?;
            }
            ClockControl::Wall => {
                return Err(
                    "runtime-play cannot prove a wall-clock installation through its public \
                     backend readback"
                        .to_owned(),
                );
            }
        }
        let adapter = Self {
            backend,
            filesystem_root: filesystem_root.to_path_buf(),
            user_data_root,
        };
        adapter.verify_declared_clock(clock)?;
        Ok(adapter)
    }

    #[must_use]
    pub fn installation(&self) -> InstalledAdapterReport {
        let clock = self
            .backend
            .controlled_clock()
            .map_or(InstalledClockControl::None, |clock| {
                InstalledClockControl::FixedSeconds {
                    seconds_bits: clock.frame_delta_secs.to_bits(),
                }
            });
        InstalledAdapterReport::observed(
            ScenarioAdapter::RuntimePlay,
            self.filesystem_root.clone(),
            InstalledAdapterReport::SHARED_SCENARIO_WORKSPACE,
            clock,
            InstalledRandomnessControl::None,
        )
    }

    #[must_use]
    pub fn user_data_root(&self) -> &Path {
        &self.user_data_root
    }

    fn verify_declared_clock(&self, expected: ClockControl) -> Result<(), String> {
        match (expected, self.installation().clock()) {
            (ClockControl::None, InstalledClockControl::None) => Ok(()),
            (
                ClockControl::Fixed(timestep),
                InstalledClockControl::FixedSeconds { seconds_bits },
            ) => {
                let expected_seconds = fixed_timestep_seconds(timestep)?;
                if seconds_bits == expected_seconds.to_bits() {
                    Ok(())
                } else {
                    Err(format!(
                        "runtime-play reported timestep bits {seconds_bits:#010x}; reviewed \
                         timestep `{timestep}` requires {:#010x}",
                        expected_seconds.to_bits()
                    ))
                }
            }
            (ClockControl::Wall, InstalledClockControl::Wall) => Ok(()),
            (expected, actual) => Err(format!(
                "runtime-play reported clock control {actual:?}; reviewed metadata requires \
                 `{}`",
                expected.tag()
            )),
        }
    }

    pub fn enter(&mut self, node_file: &NodeFile) -> Result<PlayStepResult, PlayError> {
        self.backend.enter(node_file, &self.filesystem_root)
    }

    pub fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        self.backend.step(frames)
    }

    pub fn snapshot(&self) -> Result<NodeFile, PlayError> {
        self.backend.snapshot()
    }

    pub fn exit(&mut self) -> Result<(), PlayError> {
        self.backend.exit()
    }

    pub fn run_constructed<S, T>(
        &mut self,
        frames: u32,
        configure: impl FnOnce(&mut App) -> Result<S, String>,
        project: impl FnOnce(&App, S) -> Result<T, String>,
    ) -> Result<T, String> {
        if frames == 0 {
            return Err(
                "constructed runtime-play execution requires at least one frame".to_owned(),
            );
        }
        let timestep = self
            .backend
            .controlled_clock()
            .and_then(|clock| clock.fixed_delta_secs)
            .ok_or_else(|| {
                "constructed runtime-play execution requires an installed fixed timestep".to_owned()
            })?;
        let mut app = App::new();
        app.world
            .insert_resource(FixedTimestep::with_fixed_delta(timestep));
        let execution = (|| {
            let configured = configure(&mut app)?;
            catch_unwind(AssertUnwindSafe(|| {
                app.schedule.initialize(&mut app.world);
            }))
            .map_err(|payload| {
                format!(
                    "constructed runtime-play schedule initialization panicked: {}",
                    crate::scenario::panic_payload(payload)
                )
            })?;
            for frame in 1..=frames {
                app.world
                    .get_resource_mut::<FixedTimestep>()
                    .ok_or_else(|| {
                        "constructed runtime removed its installed fixed timestep".to_owned()
                    })?
                    .delta_secs = timestep;
                app.update_guarded().map_err(|error| {
                    format!("constructed runtime-play frame {frame} failed: {error}")
                })?;
            }
            project(&app, configured)
        })();
        let shutdown = app
            .shutdown()
            .map_err(|error| format!("constructed runtime-play shutdown failed: {error}"));
        match (execution, shutdown) {
            (Ok(value), Ok(())) => Ok(value),
            (Err(error), Ok(())) => Err(error),
            (Ok(_), Err(shutdown)) => Err(shutdown),
            (Err(error), Err(shutdown)) => Err(format!("{error}; {shutdown}")),
        }
    }

    #[cfg(test)]
    pub(crate) fn unconfigured_for_test(filesystem_root: &Path, scenario_root: &Path) -> Self {
        let user_data_root = scenario_root.join("user");
        Self {
            backend: RuntimePlayBackend::new(LINKED_PACKAGES)
                .with_user_paths(AcaciaPaths::from_root(&user_data_root)),
            filesystem_root: filesystem_root.to_path_buf(),
            user_data_root,
        }
    }

    #[cfg(test)]
    pub(crate) fn verify_declared_clock_for_test(
        &self,
        expected: ClockControl,
    ) -> Result<(), String> {
        self.verify_declared_clock(expected)
    }
}

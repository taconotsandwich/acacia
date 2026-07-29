use std::path::{Path, PathBuf};

use acacia_editor_play::{PlayError, PlayModeBackend, PlayStepResult};
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_node::NodeFile;

use super::{
    installation::fixed_timestep_seconds, InstalledAdapterReport, InstalledClockControl,
    InstalledRandomnessControl,
};
use crate::{ClockControl, RandomnessControl, ScenarioAdapter};

/// The real direct runtime-play boundary for one acceptance scenario.
///
/// Construction installs the reviewed clock control and verifies it through
/// the backend's public readback before the adapter can enter play mode.
#[derive(Debug)]
pub struct RuntimePlayAdapter {
    backend: RuntimePlayBackend,
    filesystem_root: PathBuf,
}

impl RuntimePlayAdapter {
    pub(in crate::scenario) fn install(
        clock: ClockControl,
        randomness: RandomnessControl,
        filesystem_root: &Path,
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
        let mut backend = RuntimePlayBackend::new();
        match clock {
            ClockControl::None => {}
            ClockControl::Fixed(timestep) => {
                let seconds = fixed_timestep_seconds(timestep)?;
                backend.set_controlled_timestep(seconds).map_err(|error| {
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
        };
        adapter.verify_declared_clock(clock)?;
        Ok(adapter)
    }

    #[must_use]
    pub fn installation(&self) -> InstalledAdapterReport {
        let clock =
            self.backend
                .controlled_timestep()
                .map_or(InstalledClockControl::None, |seconds| {
                    InstalledClockControl::FixedSeconds {
                        seconds_bits: seconds.to_bits(),
                    }
                });
        InstalledAdapterReport::observed(
            ScenarioAdapter::RuntimePlay,
            self.filesystem_root.clone(),
            clock,
            InstalledRandomnessControl::None,
        )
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

    #[cfg(test)]
    pub(crate) fn unconfigured_for_test(filesystem_root: &Path) -> Self {
        Self {
            backend: RuntimePlayBackend::new(),
            filesystem_root: filesystem_root.to_path_buf(),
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

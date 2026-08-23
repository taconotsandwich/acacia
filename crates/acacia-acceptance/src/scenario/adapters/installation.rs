use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use crate::scenario::ScenarioScope;
use crate::{ClockControl, FixedTimestep, RandomnessControl, ScenarioAdapter, ScenarioMetadata};

/// Clock control observed from a concrete adapter after installation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InstalledClockControl {
    /// The adapter exposes no controlled clock.
    None,
    /// The adapter reports an installed fixed timestep by its exact `f32`
    /// representation.
    FixedSeconds { seconds_bits: u32 },
    /// The adapter reports that it is driven by the host wall clock.
    Wall,
}

impl InstalledClockControl {
    #[must_use]
    pub const fn fixed_seconds(self) -> Option<f32> {
        match self {
            Self::FixedSeconds { seconds_bits } => Some(f32::from_bits(seconds_bits)),
            Self::None | Self::Wall => None,
        }
    }
}

/// Randomness control observed from a concrete adapter after installation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InstalledRandomnessControl {
    /// The adapter exposes no installed random seed.
    None,
    /// The adapter reports the exact seed it installed.
    Seed(u64),
}

/// Workspace ownership observed from a concrete adapter after installation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum InstalledWorkspaceOwnership {
    /// The adapter operates on the shared scenario workspace.
    SharedScenarioWorkspace,
    /// The adapter owns an independent copy of the reviewed fixture.
    IndependentFixtureCopy,
}

impl InstalledWorkspaceOwnership {
    pub(crate) const fn is_shared_scenario_workspace(self) -> bool {
        matches!(self, Self::SharedScenarioWorkspace)
    }
}

/// Controls observed from one concrete boundary adapter.
///
/// There is intentionally no public constructor. Adapter implementations
/// create reports from their boundary readback rather than from authored
/// scenario metadata.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InstalledAdapterReport {
    adapter: ScenarioAdapter,
    filesystem_root: PathBuf,
    workspace_ownership: InstalledWorkspaceOwnership,
    clock: InstalledClockControl,
    randomness: InstalledRandomnessControl,
}

impl InstalledAdapterReport {
    pub(crate) const SHARED_SCENARIO_WORKSPACE: InstalledWorkspaceOwnership =
        InstalledWorkspaceOwnership::SharedScenarioWorkspace;
    pub(crate) const INDEPENDENT_FIXTURE_COPY: InstalledWorkspaceOwnership =
        InstalledWorkspaceOwnership::IndependentFixtureCopy;

    pub(super) fn observed(
        adapter: ScenarioAdapter,
        filesystem_root: PathBuf,
        workspace_ownership: InstalledWorkspaceOwnership,
        clock: InstalledClockControl,
        randomness: InstalledRandomnessControl,
    ) -> Self {
        Self {
            adapter,
            filesystem_root,
            workspace_ownership,
            clock,
            randomness,
        }
    }

    #[cfg(test)]
    pub(crate) fn observed_for_test(
        adapter: ScenarioAdapter,
        filesystem_root: PathBuf,
        workspace_ownership: InstalledWorkspaceOwnership,
        clock: InstalledClockControl,
        randomness: InstalledRandomnessControl,
    ) -> Self {
        Self::observed(
            adapter,
            filesystem_root,
            workspace_ownership,
            clock,
            randomness,
        )
    }

    #[must_use]
    pub const fn adapter(&self) -> ScenarioAdapter {
        self.adapter
    }

    #[must_use]
    pub fn filesystem_root(&self) -> &Path {
        &self.filesystem_root
    }

    #[must_use]
    pub(crate) const fn workspace_ownership(&self) -> InstalledWorkspaceOwnership {
        self.workspace_ownership
    }

    #[must_use]
    pub const fn clock(&self) -> InstalledClockControl {
        self.clock
    }

    #[must_use]
    pub const fn randomness(&self) -> InstalledRandomnessControl {
        self.randomness
    }
}

#[derive(Debug, Default)]
pub(in crate::scenario) struct InstalledAdapterRegistry {
    installed: BTreeSet<ScenarioAdapter>,
    rejected_installations: Vec<String>,
}

impl InstalledAdapterRegistry {
    pub(in crate::scenario) fn record(
        &mut self,
        declared: &BTreeSet<ScenarioAdapter>,
        adapter: ScenarioAdapter,
    ) -> Result<(), String> {
        if !declared.contains(&adapter) {
            let error = format!(
                "adapter `{}` was installed but is not declared by the reviewed scenario",
                adapter.as_str()
            );
            self.rejected_installations.push(error.clone());
            return Err(error);
        }
        if self.installed.contains(&adapter) {
            let error = format!(
                "adapter `{}` was installed more than once",
                adapter.as_str()
            );
            self.rejected_installations.push(error.clone());
            return Err(error);
        }
        self.installed.insert(adapter);
        Ok(())
    }

    pub(in crate::scenario) fn reject(&mut self, message: impl Into<String>) -> String {
        let message = message.into();
        self.rejected_installations.push(message.clone());
        message
    }

    pub(in crate::scenario) fn validation_failures(
        &self,
        metadata: &ScenarioMetadata,
        reports: &[InstalledAdapterReport],
    ) -> Vec<String> {
        let mut failures = self.rejected_installations.clone();
        let reported = reports
            .iter()
            .map(InstalledAdapterReport::adapter)
            .collect::<BTreeSet<_>>();
        if reported != self.installed {
            failures.push(format!(
                "live adapter report inventory does not match installed adapter ownership; \
                 owned={:?}, reported={:?}",
                adapter_names(&self.installed),
                adapter_names(&reported)
            ));
        }
        let missing = metadata
            .adapters
            .difference(&reported)
            .map(|adapter| adapter.as_str())
            .collect::<Vec<_>>();
        let unexpected = reported
            .difference(&metadata.adapters)
            .map(|adapter| adapter.as_str())
            .collect::<Vec<_>>();
        if !missing.is_empty() || !unexpected.is_empty() {
            failures.push(format!(
                "installed adapter set does not exactly match reviewed metadata; \
                 missing={missing:?}, unexpected={unexpected:?}"
            ));
        }
        validate_clock(metadata.clock, reports.iter(), &mut failures);
        validate_randomness(metadata.randomness, reports.iter(), &mut failures);
        failures
    }
}

impl ScenarioScope {
    #[must_use]
    pub fn installed_adapter_reports(&self) -> Vec<InstalledAdapterReport> {
        let mut reports = Vec::with_capacity(16);
        if let Some(runtime_play) = &self.runtime_play {
            reports.push(runtime_play.installation());
        }
        if let Some(asset_server) = &self.asset_server {
            reports.push(asset_server.installation());
        }
        if let Some(cargo_process) = &self.cargo_process {
            reports.push(cargo_process.installation());
        }
        if let Some(cli_process) = &self.cli_process {
            reports.push(cli_process.installation());
        }
        if let Some(editor_ui) = &self.editor_ui {
            reports.push(editor_ui.installation());
        }
        #[cfg(unix)]
        if let Some(editor_ndjson_process) = &self.editor_ndjson_process {
            reports.push(editor_ndjson_process.installation());
        }
        #[cfg(unix)]
        if let Some(editor_session) = &self.editor_session {
            reports.push(editor_session.installation());
        }
        if let Some(gpu_readback) = &self.gpu_readback {
            reports.push(gpu_readback.installation());
        }
        if let Some(import_process) = &self.import_process {
            reports.push(import_process.installation());
        }
        if let Some(input_frame) = &self.input_frame {
            reports.push(input_frame.installation());
        }
        if let Some(loopback) = &self.loopback {
            reports.push(loopback.installation());
        }
        if let Some(managed_coreclr) = &self.managed_coreclr {
            reports.push(managed_coreclr.installation());
        }
        if let Some(navigation_query) = &self.navigation_query {
            reports.push(navigation_query.installation());
        }
        if let Some(persistence_store) = &self.persistence_store {
            reports.push(persistence_store.installation());
        }
        if let Some(semantic_ui) = &self.semantic_ui {
            reports.push(semantic_ui.installation());
        }
        if let Some(platform_build) = &self.platform_build {
            reports.push(platform_build.installation());
        }
        reports
    }
}

fn adapter_names(adapters: &BTreeSet<ScenarioAdapter>) -> Vec<&'static str> {
    adapters.iter().map(|adapter| adapter.as_str()).collect()
}

fn validate_clock<'a>(
    expected: ClockControl,
    reports: impl Iterator<Item = &'a InstalledAdapterReport>,
    failures: &mut Vec<String>,
) {
    let installed = reports
        .map(|report| (report.adapter(), report.clock()))
        .collect::<Vec<_>>();
    match expected {
        ClockControl::None => {
            for (adapter, clock) in installed {
                if clock != InstalledClockControl::None {
                    failures.push(format!(
                        "adapter `{}` installed clock control {clock:?} for reviewed `@clock:none`",
                        adapter.as_str()
                    ));
                }
            }
        }
        ClockControl::Fixed(timestep) => {
            let expected_seconds = fixed_timestep_seconds(timestep);
            match expected_seconds {
                Ok(expected_seconds) => {
                    let expected_bits = expected_seconds.to_bits();
                    let mut matching = false;
                    for (adapter, clock) in installed {
                        match clock {
                            InstalledClockControl::FixedSeconds { seconds_bits }
                                if seconds_bits == expected_bits =>
                            {
                                matching = true;
                            }
                            InstalledClockControl::None => {}
                            other => failures.push(format!(
                                "adapter `{}` installed clock control {other:?}; reviewed timestep \
                                 `{timestep}` requires exact seconds bits {expected_bits:#010x}",
                                adapter.as_str()
                            )),
                        }
                    }
                    if !matching {
                        failures.push(format!(
                            "reviewed timestep `{timestep}` was not observed from any installed \
                             adapter"
                        ));
                    }
                }
                Err(error) => failures.push(error),
            }
        }
        ClockControl::Wall => {
            let mut matching = false;
            for (adapter, clock) in installed {
                match clock {
                    InstalledClockControl::Wall => matching = true,
                    InstalledClockControl::None => {}
                    other => failures.push(format!(
                        "adapter `{}` installed clock control {other:?} for reviewed \
                         `@clock:wall`",
                        adapter.as_str()
                    )),
                }
            }
            if !matching {
                failures.push(
                    "reviewed wall clock was not observed from any installed adapter".to_owned(),
                );
            }
        }
    }
}

fn validate_randomness<'a>(
    expected: RandomnessControl,
    reports: impl Iterator<Item = &'a InstalledAdapterReport>,
    failures: &mut Vec<String>,
) {
    let installed = reports
        .map(|report| (report.adapter(), report.randomness()))
        .collect::<Vec<_>>();
    match expected {
        RandomnessControl::None => {
            for (adapter, randomness) in installed {
                if randomness != InstalledRandomnessControl::None {
                    failures.push(format!(
                        "adapter `{}` installed randomness control {randomness:?} for reviewed \
                         `@randomness:none`",
                        adapter.as_str()
                    ));
                }
            }
        }
        RandomnessControl::Seed(expected_seed) => {
            let mut matching = false;
            for (adapter, randomness) in installed {
                match randomness {
                    InstalledRandomnessControl::Seed(actual_seed)
                        if actual_seed == expected_seed =>
                    {
                        matching = true;
                    }
                    InstalledRandomnessControl::None => {}
                    other => failures.push(format!(
                        "adapter `{}` installed randomness control {other:?}; reviewed seed is \
                         `{expected_seed}`",
                        adapter.as_str()
                    )),
                }
            }
            if !matching {
                failures.push(format!(
                    "reviewed seed `{expected_seed}` was not observed from any installed adapter"
                ));
            }
        }
    }
}

pub(crate) fn fixed_timestep_seconds(timestep: FixedTimestep) -> Result<f32, String> {
    let seconds = timestep.numerator() as f64 / timestep.denominator() as f64;
    let seconds = seconds as f32;
    if !seconds.is_finite() || seconds <= 0.0 {
        return Err(format!(
            "reviewed timestep `{timestep}` cannot be represented as positive finite f32 seconds"
        ));
    }
    Ok(seconds)
}

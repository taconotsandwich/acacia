//! The one engine profile a mutation run scopes the verifier to: every
//! `just plan` and `just check` of the run gets the same `--engine-profile`,
//! so the gate, the baselines and the features of every mutant follow one
//! set of packages.

use std::path::Path;

use acacia_dev_catalog::engine_profile::{EngineProfilePlan, resolve_profile};

/// The run's engine profile, resolved once before the gate plans.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct EngineProfile {
    /// What every `just plan` and `just check` of the run gets as
    /// `--engine-profile`.
    pub(super) selector: String,
    pub(super) label: String,
    /// `given` for an explicit `--engine-profile`, else `default`.
    pub(super) source: String,
    /// Every enabled package, the required one and `requires` included.
    pub(super) enabled: Vec<String>,
}

impl EngineProfile {
    pub(super) fn from_plan(plan: EngineProfilePlan) -> Self {
        Self {
            selector: plan.selector,
            label: plan.label,
            source: plan.source,
            enabled: plan.enabled,
        }
    }

    /// The arguments every plan and check of the run takes.
    pub(super) fn arguments(&self) -> [&str; 2] {
        ["--engine-profile", &self.selector]
    }

    /// `<label> (<source>, <n> packages)`; the source is left out when it is
    /// the label, as run-steps prints it.
    pub(super) fn describe(&self) -> String {
        let count = self.enabled.len();
        let packages = format!("{count} package{}", if count == 1 { "" } else { "s" });
        if self.label == self.source {
            format!("{} ({packages})", self.label)
        } else {
            format!("{} ({}, {packages})", self.label, self.source)
        }
    }

    /// The line a run prints once it has resolved its profile.
    pub(super) fn announce(&self) -> String {
        format!(
            "==> Engine profile {}; every just plan and just check gets --engine-profile {}",
            self.describe(),
            self.selector
        )
    }
}

/// The profile `given` selects, or else the default one every verifier entry
/// point resolves.
pub(super) fn resolve(root: &Path, given: Option<&str>) -> Result<EngineProfile, String> {
    resolve_profile(root, given)
        .map(EngineProfile::from_plan)
        .map_err(|error| error.to_string())
}

#[cfg(test)]
#[path = "../tests/mutants/profile.rs"]
mod tests;

//! The counter baseline the verify step gates the harness's own run on.
//!
//! The UI work counters are deterministic, so any counter that differs
//! from the checked-in baseline fails the gate; timings are not gated.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::report::{Report, ScenarioReport};

/// The counters each scenario of the harness's own run did, checked in for
/// the verify step to gate on.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Baseline {
    /// The frames each scenario ran.
    pub frames: usize,
    pub scenarios: BTreeMap<String, BTreeMap<String, u64>>,
}

impl Baseline {
    /// The counters of every scenario of `report`, which ran `frames` frames each.
    pub fn of(report: &Report, frames: usize) -> Self {
        Self {
            frames,
            scenarios: report
                .scenarios
                .iter()
                .map(|scenario| (scenario.name.clone(), scenario.counters.clone()))
                .collect(),
        }
    }

    pub fn read(path: &Path) -> std::io::Result<Self> {
        let text = std::fs::read_to_string(path)?;
        serde_json::from_str(&text).map_err(std::io::Error::other)
    }

    pub fn write(&self, path: &Path) -> std::io::Result<()> {
        let json = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(path, json + "\n")
    }

    /// Every way the counters of `scenario` differ from this baseline's.
    pub fn gate(&self, scenario: &ScenarioReport) -> Vec<String> {
        let name = &scenario.name;
        if scenario.frames != self.frames {
            return vec![format!(
                "{name} ran {} frames, the baseline {}",
                scenario.frames, self.frames
            )];
        }
        let Some(baseline) = self.scenarios.get(name) else {
            return vec![format!("{name} is not in the baseline")];
        };
        let counters: BTreeSet<&String> = baseline.keys().chain(scenario.counters.keys()).collect();
        counters
            .into_iter()
            .filter_map(|counter| {
                let expected = baseline.get(counter).copied().unwrap_or(0);
                let actual = scenario.counters.get(counter).copied().unwrap_or(0);
                (expected != actual)
                    .then(|| format!("{name} {counter}: baseline {expected}, now {actual}"))
            })
            .collect()
    }
}

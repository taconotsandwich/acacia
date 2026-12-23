//! The plan Play starts and the numbers of the presets, as the user chose
//! them. They are the editor's state for the project, not the project's.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::package::PresetCounts;

use super::plans::CLIENT_PLAN;

const PLAN_CHOICE_SCHEMA: u32 = 0;

/// Why the stored choice cannot be read or written.
#[derive(Debug, thiserror::Error)]
pub(super) enum PlanChoiceError {
    #[error(transparent)]
    IO(#[from] io::Error),
    #[error(transparent)]
    Syntax(#[from] toml::de::Error),
    #[error(transparent)]
    Serialize(#[from] toml::ser::Error),
    #[error("unsupported version {0}; expected {PLAN_CHOICE_SCHEMA}")]
    UnsupportedVersion(u32),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PlanChoice {
    schema: u32,
    plan: String,
    /// The numbers the user set, by the name of their preset.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    presets: BTreeMap<String, PresetCounts<Option<u16>>>,
}

impl Default for PlanChoice {
    fn default() -> Self {
        Self {
            schema: PLAN_CHOICE_SCHEMA,
            plan: CLIENT_PLAN.to_owned(),
            presets: BTreeMap::new(),
        }
    }
}

impl PlanChoice {
    pub(super) fn plan(&self) -> &str {
        &self.plan
    }

    /// Choose `plan`, and keep the numbers of every preset.
    pub(super) fn choose(&mut self, plan: &str) {
        plan.clone_into(&mut self.plan);
    }

    /// The numbers the user set of `preset`.
    pub(super) fn counts(&self, preset: &str) -> PresetCounts<Option<u16>> {
        self.presets.get(preset).copied().unwrap_or_default()
    }

    /// Take each number `counts` sets of `preset`, and keep the others.
    pub(super) fn set_counts(&mut self, preset: &str, counts: PresetCounts<Option<u16>>) {
        let counts = counts.zip_with(self.counts(preset), Option::or);
        self.presets.insert(preset.to_owned(), counts);
    }

    /// The choice stored at `path`, or the default when there is none.
    pub(super) fn load(path: &Path) -> Result<Self, PlanChoiceError> {
        let text = match std::fs::read_to_string(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            text => text?,
        };
        let choice: Self = toml::from_str(&text)?;
        if choice.schema != PLAN_CHOICE_SCHEMA {
            return Err(PlanChoiceError::UnsupportedVersion(choice.schema));
        }
        Ok(choice)
    }

    pub(super) fn save(&self, path: &Path) -> Result<(), PlanChoiceError> {
        let text = toml::to_string(self)?;
        Ok(acacia_paths::durable_fs::atomic_write(path, text.as_bytes())?)
    }
}

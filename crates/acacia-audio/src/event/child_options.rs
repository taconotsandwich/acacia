use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::AudioError;

/// How a container starts the event it selects, with the meaning the same
/// fields have on [`Instrument::Nested`](super::Instrument::Nested).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChildOptions {
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub parameters: BTreeMap<String, f32>,
    pub inherit_parameters: bool,
    pub inherit_bus: bool,
}

impl ChildOptions {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub(super) fn validate(&self) -> Result<(), AudioError> {
        super::reference::validate_overrides(&self.parameters)
    }
}

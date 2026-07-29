use acacia_validation::NegativeControlId;

use crate::evidence::ObservationId;

use super::ScenarioFailureConstructionError;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScenarioEvidenceInventoryFailure {
    missing_observations: Vec<ObservationId>,
    missing_negative_controls: Vec<NegativeControlId>,
}

impl ScenarioEvidenceInventoryFailure {
    pub(super) fn new(
        missing_observations: Vec<ObservationId>,
        missing_negative_controls: Vec<NegativeControlId>,
    ) -> Result<Self, ScenarioFailureConstructionError> {
        if missing_observations.is_empty() && missing_negative_controls.is_empty() {
            return Err(ScenarioFailureConstructionError::EmptyEvidenceInventory);
        }
        if !is_canonical_unique(&missing_observations)
            || !is_canonical_unique(&missing_negative_controls)
        {
            return Err(ScenarioFailureConstructionError::NonCanonicalEvidenceInventory);
        }
        Ok(Self {
            missing_observations,
            missing_negative_controls,
        })
    }

    #[must_use]
    pub fn missing_observations(&self) -> &[ObservationId] {
        &self.missing_observations
    }

    #[must_use]
    pub fn missing_negative_controls(&self) -> &[NegativeControlId] {
        &self.missing_negative_controls
    }
}

fn is_canonical_unique<T: Ord>(values: &[T]) -> bool {
    values.windows(2).all(|pair| pair[0] < pair[1])
}

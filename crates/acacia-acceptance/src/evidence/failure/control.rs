use acacia_validation::{MutationId, MutationOutcome, NegativeControlId};

use super::ScenarioFailureConstructionError;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScenarioNegativeControlFailure {
    control_id: NegativeControlId,
    mutation_id: MutationId,
    outcome: MutationOutcome,
}

impl ScenarioNegativeControlFailure {
    pub(super) fn new(
        control_id: NegativeControlId,
        mutation_id: MutationId,
        outcome: MutationOutcome,
    ) -> Result<Self, ScenarioFailureConstructionError> {
        if outcome == MutationOutcome::Caught {
            return Err(ScenarioFailureConstructionError::CaughtNegativeControl);
        }
        Ok(Self {
            control_id,
            mutation_id,
            outcome,
        })
    }

    #[must_use]
    pub const fn control_id(&self) -> &NegativeControlId {
        &self.control_id
    }

    #[must_use]
    pub const fn mutation_id(&self) -> &MutationId {
        &self.mutation_id
    }

    #[must_use]
    pub const fn outcome(&self) -> MutationOutcome {
        self.outcome
    }
}

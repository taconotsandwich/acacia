use acacia_validation::{MutationOutcome, ValidationOutcome};

use super::report_mapping::{aggregate_complete_control_outcomes, aggregate_scenario_outcomes};

#[test]
fn canonical_row_precedence_is_failed_disputed_unavailable_skipped_passed() {
    use crate::ScenarioOutcome::{Disputed, Failed, Passed, Skipped, Unavailable};

    assert_eq!(
        aggregate_scenario_outcomes(&[Passed, Skipped, Unavailable, Disputed, Failed]),
        ValidationOutcome::Failed
    );
    assert_eq!(
        aggregate_scenario_outcomes(&[Passed, Skipped, Unavailable, Disputed]),
        ValidationOutcome::Disputed
    );
    assert_eq!(
        aggregate_scenario_outcomes(&[Passed, Skipped, Unavailable]),
        ValidationOutcome::Unavailable
    );
    assert_eq!(
        aggregate_scenario_outcomes(&[Passed, Skipped]),
        ValidationOutcome::Skipped
    );
    assert_eq!(
        aggregate_scenario_outcomes(&[Passed]),
        ValidationOutcome::Passed
    );
}

#[test]
fn outline_control_projection_requires_every_row_and_uses_red_precedence() {
    use MutationOutcome::{Caught, Survived, Timeout, Unviable};

    assert_eq!(
        aggregate_complete_control_outcomes(&[Some(Caught), None]),
        None
    );
    assert_eq!(
        aggregate_complete_control_outcomes(&[Some(Caught), Some(Timeout)]),
        Some(Timeout)
    );
    assert_eq!(
        aggregate_complete_control_outcomes(&[Some(Timeout), Some(Unviable)]),
        Some(Unviable)
    );
    assert_eq!(
        aggregate_complete_control_outcomes(&[Some(Unviable), Some(Survived)]),
        Some(Survived)
    );
    assert_eq!(
        aggregate_complete_control_outcomes(&[Some(Caught), Some(Caught)]),
        Some(Caught)
    );
}

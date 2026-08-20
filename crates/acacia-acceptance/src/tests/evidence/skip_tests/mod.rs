use std::num::NonZeroUsize;

use super::{
    failure::{ScenarioStepKind, ScenarioStepPhase},
    skip::{ScenarioSkip, ScenarioSkipConstructionError},
};

fn line(value: usize) -> NonZeroUsize {
    NonZeroUsize::new(value).expect("test source line is nonzero")
}

#[test]
fn skip_retains_exact_runtime_step_identity() {
    let background = ScenarioSkip::runtime_step(
        ScenarioStepPhase::Background,
        ScenarioStepKind::Given,
        line(7),
        "the fixture is installed",
        "a preceding background step failed",
    )
    .unwrap();
    assert_eq!(background.phase(), ScenarioStepPhase::Background);
    assert_eq!(background.kind(), ScenarioStepKind::Given);
    assert_eq!(background.source_line(), line(7));
    assert_eq!(background.text(), "the fixture is installed");
    assert_eq!(background.reason(), "a preceding background step failed");

    let scenario = ScenarioSkip::runtime_step(
        ScenarioStepPhase::Scenario,
        ScenarioStepKind::Then,
        line(21),
        "the projection matches",
        "the preceding When failed",
    )
    .unwrap();
    assert_eq!(scenario.phase(), ScenarioStepPhase::Scenario);
    assert_eq!(scenario.kind(), ScenarioStepKind::Then);
    assert_eq!(scenario.source_line(), line(21));
    assert_eq!(scenario.text(), "the projection matches");
    assert_eq!(scenario.reason(), "the preceding When failed");
}

#[test]
fn skip_reasons_reject_empty_and_noncanonical_text() {
    for (reason, expected) in [
        ("", ScenarioSkipConstructionError::EmptyReason),
        ("   ", ScenarioSkipConstructionError::EmptyReason),
        (
            " leading whitespace",
            ScenarioSkipConstructionError::NonCanonicalReason,
        ),
        (
            "trailing whitespace ",
            ScenarioSkipConstructionError::NonCanonicalReason,
        ),
        (
            "two\nlines",
            ScenarioSkipConstructionError::NonCanonicalReason,
        ),
        (
            "tab\tseparated",
            ScenarioSkipConstructionError::NonCanonicalReason,
        ),
    ] {
        assert_eq!(
            ScenarioSkip::runtime_step(
                ScenarioStepPhase::Scenario,
                ScenarioStepKind::When,
                line(4),
                "the action runs",
                reason,
            )
            .unwrap_err(),
            expected,
            "{reason:?}"
        );
    }
}

#[test]
fn skip_step_text_rejects_empty_and_noncanonical_text() {
    for (text, expected) in [
        ("", ScenarioSkipConstructionError::EmptyStepText),
        ("   ", ScenarioSkipConstructionError::EmptyStepText),
        (
            " leading step",
            ScenarioSkipConstructionError::NonCanonicalStepText,
        ),
        (
            "trailing step ",
            ScenarioSkipConstructionError::NonCanonicalStepText,
        ),
        (
            "multiple\nlines",
            ScenarioSkipConstructionError::NonCanonicalStepText,
        ),
        (
            "tab\tstep",
            ScenarioSkipConstructionError::NonCanonicalStepText,
        ),
    ] {
        assert_eq!(
            ScenarioSkip::runtime_step(
                ScenarioStepPhase::Scenario,
                ScenarioStepKind::When,
                line(4),
                text,
                "runtime did not execute the step",
            )
            .unwrap_err(),
            expected,
            "{text:?}"
        );
    }
}

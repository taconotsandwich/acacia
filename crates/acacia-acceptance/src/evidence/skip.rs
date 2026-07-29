use std::{fmt, num::NonZeroUsize};

use super::failure::{ScenarioStepKind, ScenarioStepPhase};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScenarioSkip {
    phase: ScenarioStepPhase,
    kind: ScenarioStepKind,
    source_line: NonZeroUsize,
    text: String,
    reason: String,
}

impl ScenarioSkip {
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "the canonical NDJSON collector cutover records runtime skip events next"
        )
    )]
    pub(crate) fn runtime_step(
        phase: ScenarioStepPhase,
        kind: ScenarioStepKind,
        source_line: NonZeroUsize,
        text: impl Into<String>,
        reason: impl Into<String>,
    ) -> Result<Self, ScenarioSkipConstructionError> {
        Ok(Self {
            phase,
            kind,
            source_line,
            text: validate_text(
                text.into(),
                ScenarioSkipConstructionError::EmptyStepText,
                ScenarioSkipConstructionError::NonCanonicalStepText,
            )?,
            reason: validate_text(
                reason.into(),
                ScenarioSkipConstructionError::EmptyReason,
                ScenarioSkipConstructionError::NonCanonicalReason,
            )?,
        })
    }

    #[must_use]
    pub const fn phase(&self) -> ScenarioStepPhase {
        self.phase
    }

    #[must_use]
    pub const fn kind(&self) -> ScenarioStepKind {
        self.kind
    }

    #[must_use]
    pub const fn source_line(&self) -> NonZeroUsize {
        self.source_line
    }

    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    #[must_use]
    pub fn reason(&self) -> &str {
        &self.reason
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScenarioSkipConstructionError {
    EmptyReason,
    NonCanonicalReason,
    EmptyStepText,
    NonCanonicalStepText,
}

impl fmt::Display for ScenarioSkipConstructionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::EmptyReason => "scenario skip reason must not be empty",
            Self::NonCanonicalReason => {
                "scenario skip reason must be trimmed, single-line text without control characters"
            }
            Self::EmptyStepText => "skipped step text must not be empty",
            Self::NonCanonicalStepText => {
                "skipped step text must be trimmed, single-line text without control characters"
            }
        };
        formatter.write_str(message)
    }
}

impl std::error::Error for ScenarioSkipConstructionError {}

fn validate_text(
    value: String,
    empty: ScenarioSkipConstructionError,
    noncanonical: ScenarioSkipConstructionError,
) -> Result<String, ScenarioSkipConstructionError> {
    if value.trim().is_empty() {
        return Err(empty);
    }
    if value.trim() != value || value.chars().any(char::is_control) {
        return Err(noncanonical);
    }
    Ok(value)
}

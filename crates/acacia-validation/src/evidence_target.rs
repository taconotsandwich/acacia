use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::evidence_error::{
    EvidenceIssue, EvidenceValidationError, ObservationKind, finish_validation,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TargetCardinality {
    pub(crate) scope: String,
    pub(crate) expected_count: usize,
    pub(crate) observed_count: usize,
    pub(crate) observed_targets: Vec<String>,
}

impl TargetCardinality {
    pub fn new(
        scope: impl Into<String>,
        expected_count: usize,
        observed_targets: Vec<String>,
    ) -> Result<Self, EvidenceValidationError> {
        let targets = Self {
            scope: scope.into(),
            expected_count,
            observed_count: observed_targets.len(),
            observed_targets,
        };
        let mut issues = Vec::new();
        targets.validate_into(0, ObservationKind::Primary, &mut issues);
        finish_validation(issues).map(|()| targets)
    }

    pub fn scope(&self) -> &str {
        &self.scope
    }

    pub fn expected_count(&self) -> usize {
        self.expected_count
    }

    pub fn observed_count(&self) -> usize {
        self.observed_count
    }

    pub fn observed_targets(&self) -> &[String] {
        &self.observed_targets
    }

    pub(crate) fn validate_into(
        &self,
        mapping_index: usize,
        observation: ObservationKind,
        issues: &mut Vec<EvidenceIssue>,
    ) {
        if self.scope.trim().is_empty() {
            issues.push(EvidenceIssue::MissingTargetScope {
                mapping_index,
                observation,
            });
        }
        if self.expected_count == 0 {
            issues.push(EvidenceIssue::ZeroExpectedTargetCount {
                mapping_index,
                observation,
            });
        }
        if self.observed_count != self.observed_targets.len() {
            issues.push(EvidenceIssue::ObservedTargetCountMismatch {
                mapping_index,
                observation,
                declared: self.observed_count,
                actual: self.observed_targets.len(),
            });
        }
        let mut seen = BTreeSet::new();
        for (target_index, target) in self.observed_targets.iter().enumerate() {
            if target.trim().is_empty() {
                issues.push(EvidenceIssue::MissingObservedTarget {
                    mapping_index,
                    observation,
                    target_index,
                });
            } else if !seen.insert(target) {
                issues.push(EvidenceIssue::DuplicateObservedTarget {
                    mapping_index,
                    observation,
                    target: target.clone(),
                });
            }
        }
    }

    pub(crate) fn is_complete(&self) -> bool {
        self.expected_count == self.observed_count
    }
}

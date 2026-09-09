use std::collections::{BTreeMap, BTreeSet};

use acacia_test::{FailureKind, TestFailure};
use acacia_validation::{
    CatalogCompleteness, RequirementCriticality, RequirementId, ValidationCatalog,
};
use serde::{Deserialize, Serialize};

use crate::TestRunReport;

pub(super) fn read_catalog(path: &std::path::Path) -> Result<ValidationCatalog, TestFailure> {
    let bytes = std::fs::read(path).map_err(|error| {
        TestFailure::new(
            FailureKind::Setup,
            format!("read contract catalog {}: {error}", path.display()),
        )
    })?;
    let catalog: ValidationCatalog = serde_json::from_slice(&bytes).map_err(|error| {
        TestFailure::new(
            FailureKind::Setup,
            format!("parse contract catalog {}: {error}", path.display()),
        )
    })?;
    validate_catalog(&catalog)?;
    Ok(catalog)
}

pub fn write_coverage_json(
    report: &ContractCoverageReport,
    path: &std::path::Path,
) -> std::io::Result<()> {
    let bytes = serde_json::to_vec_pretty(report).map_err(std::io::Error::other)?;
    std::fs::write(path, bytes)
}

fn validate_catalog(catalog: &ValidationCatalog) -> Result<(), TestFailure> {
    catalog.validate().map_err(|error| {
        TestFailure::new(
            FailureKind::Setup,
            format!("invalid contract catalog: {:?}", error.issues()),
        )
    })
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ContractCoverageReport {
    pub run_id: String,
    pub catalog_scope: String,
    pub catalog_digest: String,
    pub catalog_completeness: CatalogCompleteness,
    pub requirements: Vec<ContractCoverage>,
    pub unknown_claims: BTreeMap<String, Vec<String>>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ContractCoverage {
    pub requirement_id: RequirementId,
    pub criticality: RequirementCriticality,
    pub passing_cases: Vec<String>,
    pub unsuccessful_cases: Vec<String>,
}

impl ContractCoverageReport {
    pub fn uncovered_required(&self) -> Vec<&RequirementId> {
        self.requirements
            .iter()
            .filter(|coverage| {
                coverage.criticality != RequirementCriticality::Advisory
                    && coverage.passing_cases.is_empty()
            })
            .map(|coverage| &coverage.requirement_id)
            .collect()
    }

    pub fn require_coverage(&self) -> Result<(), TestFailure> {
        let missing = self.uncovered_required();
        if self.unknown_claims.is_empty() && missing.is_empty() {
            return Ok(());
        }
        let mut issues = Vec::new();
        if !self.unknown_claims.is_empty() {
            issues.push(format!(
                "unknown Covers contracts: {}",
                self.unknown_claims
                    .keys()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if !missing.is_empty() {
            issues.push(format!(
                "required contracts without passing tests: {}",
                missing
                    .iter()
                    .map(|id| id.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        Err(TestFailure::new(FailureKind::Assertion, issues.join("; ")))
    }
}

/// Correlates authored Covers claims with passing cases in this run. This does
/// not qualify the catalog's oracle or negative-control evidence policies.
pub fn contract_coverage(
    report: &TestRunReport,
    catalog: &ValidationCatalog,
) -> Result<ContractCoverageReport, TestFailure> {
    validate_catalog(catalog)?;
    let catalog_digest = catalog
        .digest()
        .map_err(|error| TestFailure::new(FailureKind::Setup, error.to_string()))?;
    let mut requirements = catalog
        .requirements
        .iter()
        .map(|requirement| {
            (
                requirement.id.as_str(),
                ContractCoverage {
                    requirement_id: requirement.id.clone(),
                    criticality: requirement.criticality,
                    passing_cases: Vec::new(),
                    unsuccessful_cases: Vec::new(),
                },
            )
        })
        .collect::<BTreeMap<_, _>>();
    let mut unknown_claims = BTreeMap::<String, Vec<String>>::new();
    for result in &report.results {
        for claim in result.descriptor.covers.iter().collect::<BTreeSet<_>>() {
            let id = result.descriptor.id.clone();
            if let Some(coverage) = requirements.get_mut(claim.as_str()) {
                if result.passed() {
                    coverage.passing_cases.push(id);
                } else {
                    coverage.unsuccessful_cases.push(id);
                }
            } else {
                unknown_claims.entry(claim.clone()).or_default().push(id);
            }
        }
    }
    Ok(ContractCoverageReport {
        run_id: report.run_id.clone(),
        catalog_scope: catalog.scope.clone(),
        catalog_digest: catalog_digest.to_string(),
        catalog_completeness: catalog.completeness.clone(),
        requirements: requirements.into_values().collect(),
        unknown_claims,
    })
}

#[cfg(test)]
#[path = "tests/coverage.rs"]
mod tests;

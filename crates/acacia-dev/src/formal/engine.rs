//! The formal projection of the step engine's `Step`s, for the engine's own
//! run and cache checks. The catalog projection in `projection.rs` reads the
//! justfile instead; both share its binding checks.

use std::collections::{BTreeMap, BTreeSet};

use acacia_validation::{
    CatalogProjection, ProjectionInput, ProjectionInputKind, ValidationCatalog, VerifierCommand,
    VerifierStepBinding,
};

use crate::verify::{all_steps, EvidencePolicy, Step};

use super::{
    bindings::{
        action_binding_records, formal_evidence_id, ActionBindingRecord, CatalogEvidenceRecord,
    },
    catalog::live_catalog_at_root,
    projection::{
        checked_bindings, evidence_environments, evidence_issue, finish_projection,
        projection_input, validate_catalog,
    },
};

pub(crate) fn live_step_projection() -> Result<CatalogProjection, String> {
    let steps = all_steps();
    build_step_projection(
        &live_step_catalog(&steps)?,
        &steps,
        action_binding_records()?,
    )
}

/// The formal catalog of the engine's steps.
pub(crate) fn live_step_catalog(steps: &[Step]) -> Result<ValidationCatalog, String> {
    live_catalog_at_root(&crate::workspace_root()?, step_evidence_records(steps)?)
}

pub(crate) fn build_step_projection(
    catalog: &ValidationCatalog,
    steps: &[Step],
    action_records: Vec<ActionBindingRecord>,
) -> Result<CatalogProjection, String> {
    validate_catalog(catalog)?;
    let step_bindings = exact_step_bindings(catalog, steps)?;
    finish_projection(catalog, step_bindings, action_records)
}

/// One catalog evidence definition per test-bearing step, in `all_steps()`
/// order.
fn step_evidence_records(steps: &[Step]) -> Result<Vec<CatalogEvidenceRecord>, String> {
    let mut live_ids = BTreeSet::new();
    let mut records = Vec::new();
    for step in steps {
        let step_id = step.id.as_str();
        if !live_ids.insert(step_id) {
            return Err(format!("duplicate live verifier step ID `{step_id}`"));
        }
        if !is_test_bearing(&step.evidence_policy) {
            continue;
        }
        records.push(CatalogEvidenceRecord {
            id: formal_evidence_id(step_id)?,
            environment: step.required_environment(),
        });
    }
    if records.is_empty() {
        return Err("live verifier catalog has no test-bearing steps".to_owned());
    }
    Ok(records)
}

fn exact_step_bindings(
    catalog: &ValidationCatalog,
    steps: &[Step],
) -> Result<Vec<VerifierStepBinding>, String> {
    let mut live_ids = BTreeSet::new();
    for step in steps {
        if !live_ids.insert(step.id.as_str()) {
            return Err(format!(
                "duplicate live verifier step ID `{}`",
                step.id.as_str()
            ));
        }
        if let Some(reason) = step.configuration_error() {
            return Err(format!(
                "live verifier step `{}` has invalid configuration: {reason}",
                step.id.as_str()
            ));
        }
    }

    let environments = evidence_environments(catalog);
    let mut bindings = Vec::new();
    let mut catalog_issues = Vec::new();
    for (index, step) in steps.iter().enumerate() {
        if !is_test_bearing(&step.evidence_policy) {
            continue;
        }
        let evidence_id = formal_evidence_id(step.id.as_str())?;
        if let Some(issue) = evidence_issue(
            &environments,
            step.id.as_str(),
            step.required_environment(),
            &evidence_id,
        ) {
            catalog_issues.push(issue);
            continue;
        }
        bindings.push(VerifierStepBinding {
            step_id: step.id.as_str().to_owned(),
            command: verifier_command(step),
            evidence_ids: vec![evidence_id],
            inputs: {
                let mut inputs = vec![
                    projection_input(
                        ProjectionInputKind::Policy,
                        "evidence-policy",
                        step.evidence_policy.descriptor().as_bytes(),
                    ),
                    projection_input(
                        ProjectionInputKind::Policy,
                        "artifact-contract",
                        artifact_contract(step).as_bytes(),
                    ),
                ];
                inputs.extend(required_artifact_inputs(index, step, steps)?);
                inputs
            },
        });
    }
    checked_bindings(bindings, catalog_issues)
}

fn verifier_command(step: &Step) -> VerifierCommand {
    let mut environment = step
        .env
        .iter()
        .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
        .collect::<BTreeMap<_, _>>();
    environment.extend(
        step.workspace_env
            .iter()
            .map(|(key, path)| ((*key).to_owned(), format!("<workspace>/{path}"))),
    );
    environment.insert(
        "ACACIA_VERIFIER_REQUIRED_ENVIRONMENT".to_owned(),
        step.required_environment().to_owned(),
    );
    VerifierCommand {
        program: step.program.to_owned(),
        args: step.args.iter().map(|arg| (*arg).to_owned()).collect(),
        environment,
        working_directory: "<workspace>".to_owned(),
    }
}

fn required_artifact_inputs(
    step_index: usize,
    step: &Step,
    steps: &[Step],
) -> Result<Vec<ProjectionInput>, String> {
    let mut inputs = Vec::new();
    for (artifact_index, required) in step.required_artifacts.iter().enumerate() {
        let producer = steps[..step_index].iter().rev().find(|candidate| {
            candidate
                .produced_artifacts
                .iter()
                .chain(&candidate.evidence_artifacts)
                .any(|produced| produced.path == required.path && produced.kind == required.kind)
        });
        let producer = producer.ok_or_else(|| {
            format!(
                "test-bearing verifier step `{}` requires {:?} artifact `{}` without an earlier exact producer",
                step.id.as_str(),
                required.kind,
                required.path
            )
        })?;
        let execution_identity = format!(
            "required-kind={:?}\nrequired-path={}\nproducer-execution={}",
            required.kind,
            required.path,
            producer_execution_contract(producer)
        );
        inputs.push(projection_input(
            ProjectionInputKind::Execution,
            &format!("required-artifact-{artifact_index}"),
            execution_identity.as_bytes(),
        ));
        let policy_identity = format!(
            "producer-step={}\nproducer-evidence={}\nproducer-no-cache={}",
            producer.id.as_str(),
            producer.evidence_policy.descriptor(),
            producer.no_cache
        );
        inputs.push(projection_input(
            ProjectionInputKind::Policy,
            &format!("required-artifact-{artifact_index}-producer-policy"),
            policy_identity.as_bytes(),
        ));
    }
    Ok(inputs)
}

fn artifact_contract(step: &Step) -> String {
    let mut fields = step
        .produced_artifacts
        .iter()
        .map(|artifact| format!("produces:{:?}:{}", artifact.kind, artifact.path))
        .chain(
            step.evidence_artifacts
                .iter()
                .map(|artifact| format!("evidence:{:?}:{}", artifact.kind, artifact.path)),
        )
        .chain(
            step.required_artifacts
                .iter()
                .map(|artifact| format!("requires:{:?}:{}", artifact.kind, artifact.path)),
        )
        .collect::<Vec<_>>();
    fields.sort();
    fields.join("\n")
}

fn producer_execution_contract(step: &Step) -> String {
    let mut fields = step.command_words();
    fields.push(format!("artifacts={}", artifact_contract(step)));
    fields.push(format!("environment={}", step.required_environment()));
    fields.join("\n")
}

pub(crate) fn is_test_bearing(policy: &EvidencePolicy) -> bool {
    match policy {
        EvidencePolicy::KaniProof
        | EvidencePolicy::LibtestTarget(_)
        | EvidencePolicy::DotnetTestTarget(_)
        | EvidencePolicy::AcceptanceArtifact(_)
        | EvidencePolicy::AcceptanceCatalog(_) => true,
        EvidencePolicy::RequiredCapability(required) => is_test_bearing(&required.oracle),
        EvidencePolicy::MaintenanceCommand
        | EvidencePolicy::CompileOnly
        | EvidencePolicy::ArtifactInspection(_) => false,
    }
}

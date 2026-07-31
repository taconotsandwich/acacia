use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

use acacia_validation::{
    CatalogProjection, ProjectionInput, ProjectionInputKind, ValidationCatalog, VerifierCommand,
    VerifierStepBinding,
};
use sha2::{Digest, Sha256};

use crate::{
    actions::ACTIONS,
    verify::{all_steps, EvidencePolicy, Step},
};

use super::{
    bindings::{
        action_binding_records, step_binding_records, ActionBindingRecord, StepBindingRecord,
    },
    catalog::live_catalog,
};

pub(crate) fn live_projection() -> Result<CatalogProjection, String> {
    build_projection(
        &live_catalog()?,
        &all_steps(),
        step_binding_records()?,
        action_binding_records()?,
    )
}

pub(crate) fn build_projection(
    catalog: &ValidationCatalog,
    steps: &[Step],
    step_records: Vec<StepBindingRecord>,
    action_records: Vec<ActionBindingRecord>,
) -> Result<CatalogProjection, String> {
    catalog
        .validate()
        .map_err(|error| format!("live formal catalog is invalid: {error}"))?;
    let step_bindings = exact_step_bindings(catalog, steps, step_records)?;
    let action_bindings = exact_action_bindings(action_records)?;
    CatalogProjection::build(catalog, step_bindings, action_bindings)
        .map_err(|error| format!("build live formal projection: {error}"))
}

pub(crate) fn projection_fingerprint_for_step(
    projection: &CatalogProjection,
    step_id: &str,
) -> Result<String, String> {
    projection
        .verifier_step(step_id)
        .map(|step| step.cache_fingerprint.clone())
        .ok_or_else(|| {
            format!("test-bearing verifier step `{step_id}` is absent from formal projection")
        })
}

fn exact_step_bindings(
    catalog: &ValidationCatalog,
    steps: &[Step],
    records: Vec<StepBindingRecord>,
) -> Result<Vec<VerifierStepBinding>, String> {
    let mut record_by_step = records
        .into_iter()
        .map(|record| (record.step_id, record))
        .collect::<BTreeMap<_, _>>();
    let mut live_ids = BTreeSet::new();
    let mut bindings = Vec::new();
    let mut registry_issues = Vec::new();
    let evidence_environments = catalog
        .requirements
        .iter()
        .flat_map(|requirement| &requirement.evidence)
        .map(|evidence| (&evidence.id, evidence.environment.as_str()))
        .collect::<BTreeMap<_, _>>();

    for (index, step) in steps.iter().enumerate() {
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
        if !is_test_bearing(&step.evidence_policy) {
            continue;
        }
        let Some(record) = record_by_step.remove(step.id.as_str()) else {
            registry_issues.push(format!(
                "test-bearing verifier step `{}` has no exact formal binding",
                step.id.as_str()
            ));
            continue;
        };
        let expected_evidence_id = format!("formal.{}", step.id.as_str());
        if record.evidence_id.as_str() != expected_evidence_id {
            registry_issues.push(format!(
                "test-bearing verifier step `{}` must bind exact evidence `{expected_evidence_id}`, found `{}`",
                step.id.as_str(),
                record.evidence_id
            ));
            continue;
        }
        let Some(evidence_environment) = evidence_environments.get(&record.evidence_id) else {
            registry_issues.push(format!(
                "test-bearing verifier step `{}` references unknown evidence `{}`",
                step.id.as_str(),
                record.evidence_id
            ));
            continue;
        };
        if *evidence_environment != step.required_environment() {
            registry_issues.push(format!(
                "test-bearing verifier step `{}` requires environment `{}`, but evidence `{}` declares `{evidence_environment}`",
                step.id.as_str(),
                step.required_environment(),
                record.evidence_id
            ));
            continue;
        }
        bindings.push(VerifierStepBinding {
            step_id: step.id.as_str().to_owned(),
            command: verifier_command(step),
            evidence_ids: vec![record.evidence_id],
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
    registry_issues.extend(record_by_step.keys().map(|stale| {
        format!("formal verifier binding `{stale}` does not name a live test-bearing step")
    }));
    if !registry_issues.is_empty() {
        return Err(format!(
            "formal verifier registry differs from the live catalog:\n- {}",
            registry_issues.join("\n- ")
        ));
    }
    let mut executions = BTreeMap::<(VerifierCommand, Vec<ProjectionInput>), Vec<String>>::new();
    for binding in &bindings {
        let execution_inputs = binding
            .inputs
            .iter()
            .filter(|input| input.kind == ProjectionInputKind::Execution)
            .cloned()
            .collect::<Vec<_>>();
        executions
            .entry((binding.command.clone(), execution_inputs))
            .or_default()
            .push(binding.step_id.clone());
    }
    let duplicates = executions
        .into_values()
        .filter(|steps| steps.len() > 1)
        .map(|steps| steps.join(", "))
        .collect::<Vec<_>>();
    if !duplicates.is_empty() {
        return Err(format!(
            "duplicate formal execution definitions: {}",
            duplicates.join("; ")
        ));
    }
    Ok(bindings)
}

fn exact_action_bindings(
    records: Vec<ActionBindingRecord>,
) -> Result<Vec<acacia_validation::ActionBinding>, String> {
    let mut by_display = records
        .into_iter()
        .map(|record| ((record.category, record.action), record))
        .collect::<BTreeMap<_, _>>();
    let mut bindings = Vec::new();
    for action in ACTIONS {
        let record = by_display
            .remove(&(action.category, action.action))
            .ok_or_else(|| {
                format!(
                    "action `{}/{}` has no exact formal binding",
                    action.category, action.action
                )
            })?;
        if record.binding.action_id != action.id {
            return Err(format!(
                "action `{}/{}` must retain stable ID `{}`, found `{}`",
                action.category, action.action, action.id, record.binding.action_id
            ));
        }
        bindings.push(record.binding);
    }
    if let Some(((category, action), _)) = by_display.first_key_value() {
        return Err(format!(
            "formal action binding `{category}/{action}` does not name a live action"
        ));
    }
    Ok(bindings)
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

fn projection_input(kind: ProjectionInputKind, name: &str, value: &[u8]) -> ProjectionInput {
    let mut digest = "sha256:".to_owned();
    for byte in Sha256::digest(value) {
        write!(&mut digest, "{byte:02x}").expect("writing to a string cannot fail");
    }
    ProjectionInput {
        kind,
        name: name.to_owned(),
        digest,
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
        EvidencePolicy::LibtestTarget(_)
        | EvidencePolicy::DotnetTestTarget(_)
        | EvidencePolicy::AcceptanceArtifact(_)
        | EvidencePolicy::AcceptanceCatalog(_) => true,
        EvidencePolicy::RequiredCapability(required) => is_test_bearing(&required.oracle),
        EvidencePolicy::MaintenanceCommand
        | EvidencePolicy::CompileOnly
        | EvidencePolicy::ArtifactInspection(_) => false,
    }
}

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

use acacia_validation::{
    CatalogProjection, EvidenceDefinitionId, ProjectionInput, ProjectionInputKind,
    ValidationCatalog, VerifierCommand, VerifierStepBinding,
};
use sha2::{Digest, Sha256};

use crate::{
    actions::ACTIONS,
    step_catalog::{catalog_steps, CatalogStep, EnvValue},
};

use super::{
    bindings::{
        action_binding_records, catalog_evidence_records, formal_evidence_id, ActionBindingRecord,
    },
    catalog::live_catalog_at_root,
};

pub(crate) fn live_projection() -> Result<CatalogProjection, String> {
    let root = crate::workspace_root()?;
    let steps = catalog_steps(&root)?;
    build_projection(
        &live_catalog_at_root(&root, catalog_evidence_records(&steps)?)?,
        &steps,
        action_binding_records()?,
    )
}

pub(crate) fn build_projection(
    catalog: &ValidationCatalog,
    steps: &[CatalogStep],
    action_records: Vec<ActionBindingRecord>,
) -> Result<CatalogProjection, String> {
    validate_catalog(catalog)?;
    let step_bindings = exact_step_bindings(catalog, steps)?;
    finish_projection(catalog, step_bindings, action_records)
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

pub(super) fn validate_catalog(catalog: &ValidationCatalog) -> Result<(), String> {
    catalog
        .validate()
        .map_err(|error| format!("live formal catalog is invalid: {error}"))
}

/// The projection of `catalog` with these step bindings and the action
/// registry.
pub(super) fn finish_projection(
    catalog: &ValidationCatalog,
    step_bindings: Vec<VerifierStepBinding>,
    action_records: Vec<ActionBindingRecord>,
) -> Result<CatalogProjection, String> {
    let action_bindings = exact_action_bindings(action_records)?;
    CatalogProjection::build(catalog, step_bindings, action_bindings)
        .map_err(|error| format!("build live formal projection: {error}"))
}

fn exact_step_bindings(
    catalog: &ValidationCatalog,
    steps: &[CatalogStep],
) -> Result<Vec<VerifierStepBinding>, String> {
    let mut by_id = BTreeMap::new();
    for step in steps {
        if by_id.insert(step.id.as_str(), step).is_some() {
            return Err(format!("duplicate live verifier step ID `{}`", step.id));
        }
    }

    let environments = evidence_environments(catalog);
    let mut bindings = Vec::new();
    let mut catalog_issues = Vec::new();
    for step in steps.iter().filter(|step| step.is_test_bearing()) {
        let evidence_id = formal_evidence_id(&step.id)?;
        if let Some(issue) = evidence_issue(
            &environments,
            &step.id,
            step.required_environment(),
            &evidence_id,
        ) {
            catalog_issues.push(issue);
            continue;
        }
        bindings.push(VerifierStepBinding {
            step_id: step.id.clone(),
            command: verifier_command(step),
            evidence_ids: vec![evidence_id],
            inputs: producer_inputs(step, &by_id)?,
        });
    }
    checked_bindings(bindings, catalog_issues)
}

/// The environment each catalog evidence definition declares.
pub(super) fn evidence_environments(
    catalog: &ValidationCatalog,
) -> BTreeMap<&EvidenceDefinitionId, &str> {
    catalog
        .requirements
        .iter()
        .flat_map(|requirement| &requirement.evidence)
        .map(|evidence| (&evidence.id, evidence.environment.as_str()))
        .collect()
}

/// How a test-bearing step's evidence differs from the catalog, if it does.
pub(super) fn evidence_issue(
    environments: &BTreeMap<&EvidenceDefinitionId, &str>,
    step_id: &str,
    environment: &str,
    evidence_id: &EvidenceDefinitionId,
) -> Option<String> {
    let Some(evidence_environment) = environments.get(evidence_id) else {
        return Some(format!(
            "test-bearing verifier step `{step_id}` references unknown evidence `{evidence_id}`"
        ));
    };
    (*evidence_environment != environment).then(|| {
        format!(
            "test-bearing verifier step `{step_id}` requires environment `{environment}`, but evidence `{evidence_id}` declares `{evidence_environment}`"
        )
    })
}

/// The bindings, unless the catalog differs from the steps or two steps bind
/// one execution.
pub(super) fn checked_bindings(
    bindings: Vec<VerifierStepBinding>,
    catalog_issues: Vec<String>,
) -> Result<Vec<VerifierStepBinding>, String> {
    if !catalog_issues.is_empty() {
        return Err(format!(
            "formal catalog differs from the live verifier steps:\n- {}",
            catalog_issues.join("\n- ")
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

fn verifier_command(step: &CatalogStep) -> VerifierCommand {
    let mut environment = step
        .env
        .iter()
        .map(|(key, value)| {
            let value = match value {
                EnvValue::Literal(value) => value.clone(),
                EnvValue::Workspace(path) => format!("<workspace>/{path}"),
            };
            (key.clone(), value)
        })
        .collect::<BTreeMap<_, _>>();
    environment.insert(
        "ACACIA_VERIFIER_REQUIRED_ENVIRONMENT".to_owned(),
        step.required_environment().to_owned(),
    );
    VerifierCommand {
        program: step.program().to_owned(),
        args: step.command[1..].to_vec(),
        environment,
        working_directory: "<workspace>".to_owned(),
    }
}

/// One execution input per step that `step` waits for: the producer's
/// command words and the environment it needs.
fn producer_inputs(
    step: &CatalogStep,
    by_id: &BTreeMap<&str, &CatalogStep>,
) -> Result<Vec<ProjectionInput>, String> {
    let producers = step.dependencies.iter().collect::<BTreeSet<_>>();
    producers
        .into_iter()
        .map(|id| {
            let producer = by_id.get(id.as_str()).ok_or_else(|| {
                format!(
                    "test-bearing verifier step `{}` waits for `{id}`, which is not a step",
                    step.id
                )
            })?;
            let mut execution = producer.command_words();
            execution.push(format!("environment={}", producer.required_environment()));
            Ok(projection_input(
                ProjectionInputKind::Execution,
                &format!("producer:{id}"),
                execution.join("\n").as_bytes(),
            ))
        })
        .collect()
}

pub(super) fn projection_input(
    kind: ProjectionInputKind,
    name: &str,
    value: &[u8],
) -> ProjectionInput {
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

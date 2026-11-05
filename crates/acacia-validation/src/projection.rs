use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{EvidenceDefinitionId, OracleId, RequiredEvidence, RequirementId, ValidationCatalog};

#[path = "projection/error.rs"]
mod error;

pub use error::{ProjectionBindingKind, ProjectionBuildError, ProjectionCacheError};

const DIGEST_PREFIX: &str = "sha256:";
const SHA256_HEX_LEN: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct VerifierCommand {
    pub program: String,
    pub args: Vec<String>,
    pub environment: BTreeMap<String, String>,
    pub working_directory: String,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ProjectionInput {
    pub kind: ProjectionInputKind,
    pub name: String,
    pub digest: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProjectionInputKind {
    Execution,
    Policy,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifierStepBinding {
    pub step_id: String,
    pub command: VerifierCommand,
    pub evidence_ids: Vec<EvidenceDefinitionId>,
    pub inputs: Vec<ProjectionInput>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionBinding {
    pub action_id: String,
    pub disposition: ActionDisposition,
    pub evidence_ids: Vec<EvidenceDefinitionId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ActionDisposition {
    Covered,
    Deferred,
    NotImplemented,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectedEvidenceDefinition {
    pub id: EvidenceDefinitionId,
    pub requirement_id: RequirementId,
    pub oracle_id: OracleId,
    pub environment: String,
    pub required: bool,
    pub policy_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectedVerifierStep {
    pub step_id: String,
    pub command: VerifierCommand,
    pub evidence_ids: Vec<EvidenceDefinitionId>,
    pub inputs: Vec<ProjectionInput>,
    pub cache_fingerprint: String,
}

impl ProjectedVerifierStep {
    pub fn cache_record(&self) -> ProjectionCacheRecord {
        ProjectionCacheRecord {
            step_id: self.step_id.clone(),
            cache_fingerprint: self.cache_fingerprint.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectedAction {
    pub action_id: String,
    pub disposition: ActionDisposition,
    pub evidence_ids: Vec<EvidenceDefinitionId>,
    pub requirement_ids: Vec<RequirementId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CatalogProjection {
    catalog_digest: String,
    evidence: BTreeMap<EvidenceDefinitionId, ProjectedEvidenceDefinition>,
    verifier_steps: Vec<ProjectedVerifierStep>,
    actions: Vec<ProjectedAction>,
}

impl CatalogProjection {
    pub fn build(
        catalog: &ValidationCatalog,
        verifier_steps: Vec<VerifierStepBinding>,
        actions: Vec<ActionBinding>,
    ) -> Result<Self, ProjectionBuildError> {
        catalog.validate().map_err(ProjectionBuildError::Catalog)?;
        let catalog_digest = digest_serialized("acacia-validation-catalog-v1", catalog)?;
        let evidence = project_evidence(catalog)?;
        let verifier_steps = project_verifier_steps(&catalog_digest, &evidence, verifier_steps)?;
        require_all_required_evidence_bound(&evidence, &verifier_steps)?;
        let actions = project_actions(&evidence, &verifier_steps, actions)?;
        Ok(Self {
            catalog_digest,
            evidence,
            verifier_steps,
            actions,
        })
    }

    pub fn verifier_step(&self, step_id: &str) -> Option<&ProjectedVerifierStep> {
        self.verifier_steps
            .iter()
            .find(|step| step.step_id == step_id)
    }

    pub fn action(&self, action_id: &str) -> Option<&ProjectedAction> {
        self.actions
            .iter()
            .find(|action| action.action_id == action_id)
    }

    pub fn catalog_digest(&self) -> &str {
        &self.catalog_digest
    }

    pub fn evidence(&self) -> &BTreeMap<EvidenceDefinitionId, ProjectedEvidenceDefinition> {
        &self.evidence
    }

    pub fn verifier_steps(&self) -> &[ProjectedVerifierStep] {
        &self.verifier_steps
    }

    pub fn actions(&self) -> &[ProjectedAction] {
        &self.actions
    }

    pub fn require_reusable_cache(
        &self,
        record: &ProjectionCacheRecord,
    ) -> Result<&ProjectedVerifierStep, ProjectionCacheError> {
        let step = self
            .verifier_step(&record.step_id)
            .ok_or_else(|| ProjectionCacheError::UnknownStep(record.step_id.clone()))?;
        if step.cache_fingerprint != record.cache_fingerprint {
            return Err(ProjectionCacheError::Stale {
                step_id: record.step_id.clone(),
                recorded: record.cache_fingerprint.clone(),
                expected: step.cache_fingerprint.clone(),
            });
        }
        Ok(step)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectionCacheRecord {
    pub step_id: String,
    pub cache_fingerprint: String,
}

fn project_evidence(
    catalog: &ValidationCatalog,
) -> Result<BTreeMap<EvidenceDefinitionId, ProjectedEvidenceDefinition>, ProjectionBuildError> {
    let mut projected = BTreeMap::new();
    for requirement in &catalog.requirements {
        for evidence in &requirement.evidence {
            let oracle = requirement
                .oracles
                .iter()
                .find(|oracle| oracle.id == evidence.oracle_id)
                .expect("validated evidence definitions reference an existing oracle");
            let mut negative_controls = requirement
                .negative_controls
                .iter()
                .filter(|control| control.oracle_id == evidence.oracle_id)
                .collect::<Vec<_>>();
            negative_controls.sort_by(|left, right| left.id.cmp(&right.id));
            let policy_digest = digest_serialized(
                "acacia-validation-evidence-policy-v1",
                &EvidencePolicyFingerprint {
                    requirement_id: &requirement.id,
                    requirement_statement: &requirement.statement,
                    criticality: &requirement.criticality,
                    oracle,
                    evidence,
                    negative_controls,
                },
            )?;
            projected.insert(
                evidence.id.clone(),
                ProjectedEvidenceDefinition {
                    id: evidence.id.clone(),
                    requirement_id: requirement.id.clone(),
                    oracle_id: evidence.oracle_id.clone(),
                    environment: evidence.environment.clone(),
                    required: evidence.required,
                    policy_digest,
                },
            );
        }
    }
    Ok(projected)
}

#[derive(Serialize)]
struct EvidencePolicyFingerprint<'a> {
    requirement_id: &'a RequirementId,
    requirement_statement: &'a str,
    criticality: &'a crate::RequirementCriticality,
    oracle: &'a crate::Oracle,
    evidence: &'a RequiredEvidence,
    negative_controls: Vec<&'a crate::NegativeControl>,
}

fn project_verifier_steps(
    catalog_digest: &str,
    evidence: &BTreeMap<EvidenceDefinitionId, ProjectedEvidenceDefinition>,
    bindings: Vec<VerifierStepBinding>,
) -> Result<Vec<ProjectedVerifierStep>, ProjectionBuildError> {
    let mut ids = BTreeSet::new();
    let mut executions = BTreeMap::<(VerifierCommand, Vec<ProjectionInput>), String>::new();
    let mut projected = Vec::with_capacity(bindings.len());
    for binding in bindings {
        validate_binding_id(
            ProjectionBindingKind::VerifierStep,
            &binding.step_id,
            &mut ids,
        )?;
        validate_command(&binding)?;
        let evidence_ids = validate_evidence_references(
            ProjectionBindingKind::VerifierStep,
            &binding.step_id,
            binding.evidence_ids,
            evidence,
        )?;
        let inputs = validate_inputs(&binding.step_id, binding.inputs)?;
        let execution_inputs = inputs
            .iter()
            .filter(|input| input.kind == ProjectionInputKind::Execution)
            .cloned()
            .collect::<Vec<_>>();
        if let Some(first_step_id) = executions.insert(
            (binding.command.clone(), execution_inputs),
            binding.step_id.clone(),
        ) {
            return Err(ProjectionBuildError::DuplicateCommand {
                first_step_id,
                duplicate_step_id: binding.step_id,
            });
        }
        let cache_fingerprint = step_cache_fingerprint(
            catalog_digest,
            &binding.step_id,
            &binding.command,
            &evidence_ids,
            &inputs,
        )?;
        projected.push(ProjectedVerifierStep {
            step_id: binding.step_id,
            command: binding.command,
            evidence_ids,
            inputs,
            cache_fingerprint,
        });
    }
    projected.sort_by(|left, right| left.step_id.cmp(&right.step_id));
    Ok(projected)
}

fn project_actions(
    evidence: &BTreeMap<EvidenceDefinitionId, ProjectedEvidenceDefinition>,
    verifier_steps: &[ProjectedVerifierStep],
    bindings: Vec<ActionBinding>,
) -> Result<Vec<ProjectedAction>, ProjectionBuildError> {
    let mut ids = BTreeSet::new();
    let executing_evidence = verifier_steps
        .iter()
        .flat_map(|step| step.evidence_ids.iter())
        .collect::<BTreeSet<_>>();
    let mut projected = Vec::with_capacity(bindings.len());
    for binding in bindings {
        validate_binding_id(ProjectionBindingKind::Action, &binding.action_id, &mut ids)?;
        let evidence_ids = match binding.disposition {
            ActionDisposition::Covered => {
                let evidence_ids = validate_evidence_references(
                    ProjectionBindingKind::Action,
                    &binding.action_id,
                    binding.evidence_ids,
                    evidence,
                )?;
                if let Some(unbound) = evidence_ids
                    .iter()
                    .find(|evidence_id| !executing_evidence.contains(evidence_id))
                {
                    return Err(ProjectionBuildError::CoveredActionEvidenceUnbound {
                        action_id: binding.action_id,
                        evidence_id: unbound.clone(),
                    });
                }
                evidence_ids
            }
            ActionDisposition::Deferred => validate_optional_evidence_references(
                ProjectionBindingKind::Action,
                &binding.action_id,
                binding.evidence_ids,
                evidence,
            )?,
            ActionDisposition::NotImplemented if binding.evidence_ids.is_empty() => Vec::new(),
            ActionDisposition::NotImplemented => {
                return Err(ProjectionBuildError::ActionDispositionEvidenceMismatch {
                    action_id: binding.action_id,
                    disposition: binding.disposition,
                });
            }
        };
        let requirement_ids = evidence_ids
            .iter()
            .map(|id| evidence[id].requirement_id.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        projected.push(ProjectedAction {
            action_id: binding.action_id,
            disposition: binding.disposition,
            evidence_ids,
            requirement_ids,
        });
    }
    projected.sort_by(|left, right| left.action_id.cmp(&right.action_id));
    Ok(projected)
}

fn validate_binding_id(
    kind: ProjectionBindingKind,
    id: &str,
    seen: &mut BTreeSet<String>,
) -> Result<(), ProjectionBuildError> {
    let segments = id.split('.').collect::<Vec<_>>();
    let valid = segments.len() >= 2
        && segments.iter().all(|segment| {
            let bytes = segment.as_bytes();
            !bytes.is_empty()
                && is_lowercase_alphanumeric(bytes[0])
                && is_lowercase_alphanumeric(bytes[bytes.len() - 1])
                && bytes
                    .iter()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
        });
    if !valid {
        return Err(ProjectionBuildError::InvalidBindingId {
            kind,
            id: id.to_owned(),
        });
    }
    if !seen.insert(id.to_owned()) {
        return Err(ProjectionBuildError::DuplicateBindingId {
            kind,
            id: id.to_owned(),
        });
    }
    Ok(())
}

fn validate_command(binding: &VerifierStepBinding) -> Result<(), ProjectionBuildError> {
    for (field, valid) in [
        (
            "program",
            !binding.command.program.trim().is_empty() && !binding.command.program.contains('\0'),
        ),
        (
            "working directory",
            !binding.command.working_directory.trim().is_empty()
                && !binding.command.working_directory.contains('\0'),
        ),
    ] {
        if !valid {
            return Err(ProjectionBuildError::InvalidCommand {
                step_id: binding.step_id.clone(),
                field,
            });
        }
    }
    if binding.command.environment.iter().any(|(key, value)| {
        key.trim().is_empty() || key.contains('\0') || key.contains('=') || value.contains('\0')
    }) {
        return Err(ProjectionBuildError::InvalidCommand {
            step_id: binding.step_id.clone(),
            field: "environment",
        });
    }
    if binding.command.args.iter().any(|arg| arg.contains('\0')) {
        return Err(ProjectionBuildError::InvalidCommand {
            step_id: binding.step_id.clone(),
            field: "arguments",
        });
    }
    Ok(())
}

fn validate_evidence_references(
    kind: ProjectionBindingKind,
    binding_id: &str,
    mut evidence_ids: Vec<EvidenceDefinitionId>,
    evidence: &BTreeMap<EvidenceDefinitionId, ProjectedEvidenceDefinition>,
) -> Result<Vec<EvidenceDefinitionId>, ProjectionBuildError> {
    if evidence_ids.is_empty() {
        return Err(ProjectionBuildError::MissingEvidence {
            kind,
            id: binding_id.to_owned(),
        });
    }
    evidence_ids.sort();
    for pair in evidence_ids.windows(2) {
        if pair[0] == pair[1] {
            return Err(ProjectionBuildError::DuplicateEvidenceReference {
                kind,
                id: binding_id.to_owned(),
                evidence_id: pair[0].clone(),
            });
        }
    }
    for evidence_id in &evidence_ids {
        if !evidence.contains_key(evidence_id) {
            return Err(ProjectionBuildError::UnknownEvidence {
                kind,
                id: binding_id.to_owned(),
                evidence_id: evidence_id.clone(),
            });
        }
    }
    Ok(evidence_ids)
}

fn validate_optional_evidence_references(
    kind: ProjectionBindingKind,
    binding_id: &str,
    evidence_ids: Vec<EvidenceDefinitionId>,
    evidence: &BTreeMap<EvidenceDefinitionId, ProjectedEvidenceDefinition>,
) -> Result<Vec<EvidenceDefinitionId>, ProjectionBuildError> {
    if evidence_ids.is_empty() {
        Ok(Vec::new())
    } else {
        validate_evidence_references(kind, binding_id, evidence_ids, evidence)
    }
}

fn validate_inputs(
    step_id: &str,
    mut inputs: Vec<ProjectionInput>,
) -> Result<Vec<ProjectionInput>, ProjectionBuildError> {
    inputs.sort_by(|left, right| left.name.cmp(&right.name));
    for (index, input) in inputs.iter().enumerate() {
        if input.name.trim().is_empty() || input.name.contains('\0') || !valid_digest(&input.digest)
        {
            return Err(ProjectionBuildError::InvalidInput {
                step_id: step_id.to_owned(),
                input_name: input.name.clone(),
            });
        }
        if index > 0 && inputs[index - 1].name == input.name {
            return Err(ProjectionBuildError::DuplicateInput {
                step_id: step_id.to_owned(),
                input_name: input.name.clone(),
            });
        }
    }
    Ok(inputs)
}

fn require_all_required_evidence_bound(
    evidence: &BTreeMap<EvidenceDefinitionId, ProjectedEvidenceDefinition>,
    steps: &[ProjectedVerifierStep],
) -> Result<(), ProjectionBuildError> {
    let bound = steps
        .iter()
        .flat_map(|step| step.evidence_ids.iter())
        .collect::<BTreeSet<_>>();
    if let Some(unbound) = evidence
        .values()
        .find(|definition| definition.required && !bound.contains(&definition.id))
    {
        return Err(ProjectionBuildError::UnboundRequiredEvidence(
            unbound.id.clone(),
        ));
    }
    Ok(())
}

fn step_cache_fingerprint(
    catalog_digest: &str,
    step_id: &str,
    command: &VerifierCommand,
    evidence_ids: &[EvidenceDefinitionId],
    inputs: &[ProjectionInput],
) -> Result<String, ProjectionBuildError> {
    digest_serialized(
        "acacia-validation-verifier-cache-v1",
        &StepFingerprint {
            catalog_digest,
            step_id,
            command,
            evidence_ids,
            inputs,
        },
    )
}

#[derive(Serialize)]
struct StepFingerprint<'a> {
    catalog_digest: &'a str,
    step_id: &'a str,
    command: &'a VerifierCommand,
    evidence_ids: &'a [EvidenceDefinitionId],
    inputs: &'a [ProjectionInput],
}

fn digest_serialized(domain: &str, value: &impl Serialize) -> Result<String, ProjectionBuildError> {
    let encoded = serde_json::to_vec(value)
        .map_err(|error| ProjectionBuildError::Serialization(error.to_string()))?;
    let mut hasher = Sha256::new();
    hasher.update((domain.len() as u64).to_be_bytes());
    hasher.update(domain.as_bytes());
    hasher.update((encoded.len() as u64).to_be_bytes());
    hasher.update(encoded);
    let digest = hasher.finalize();
    let mut value = String::with_capacity(DIGEST_PREFIX.len() + digest.len() * 2);
    value.push_str(DIGEST_PREFIX);
    for byte in digest {
        write!(&mut value, "{byte:02x}").expect("writing to a string cannot fail");
    }
    Ok(value)
}

fn valid_digest(value: &str) -> bool {
    value.strip_prefix(DIGEST_PREFIX).is_some_and(|hex| {
        hex.len() == SHA256_HEX_LEN
            && hex
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}

fn is_lowercase_alphanumeric(value: u8) -> bool {
    value.is_ascii_lowercase() || value.is_ascii_digit()
}

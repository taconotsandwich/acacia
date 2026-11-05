use std::{
    collections::BTreeSet,
    path::{Component, PathBuf},
};

use acacia_validation::{
    EvidenceArtifact, EvidenceDigest, OracleClass, OracleIndependence, RunIdentity, RunProvenance,
};

use crate::{
    AcceptanceEnvironment, AutomationMode, ClockControl, ExecutionTarget, FixtureFileIdentity,
    FixtureSourceKind, GherkinScenarioId, PlatformTarget, RandomnessControl, ScenarioAdapter,
    ScenarioCapability, ScenarioCaseId, ScenarioExecutionId, ScenarioReviewStatus,
    evidence::manual::manual_subject_digest, fixture::fixture_content_digest,
};

use super::{
    ManualWireDocument, WireArtifact, WireExecutionIdentity, WireFixture, WireManualJudgment,
    WireScenario, WireScenarioMetadata, WireSubject, WireTarget, binding_digest, scenario_digest,
};

impl ManualWireDocument {
    pub(super) fn validate(&self) -> Result<(), String> {
        let parts = self.parts()?;
        validate_subject(parts.subject)?;
        require_canonical_text(
            &parts.review.reviewer_identity,
            "manual reviewer identity assertion",
        )?;
        require_canonical_text(&parts.review.procedure, "manual review procedure")?;
        let _artifact = decoded_artifact(parts.artifact)?;
        let mut previous = None;
        let mut scenario_digests = Vec::with_capacity(parts.scenarios.len());
        let mut conforms = 0_u64;
        let mut does_not_conform = 0_u64;
        for (declared_digest, scenario) in &parts.scenarios {
            validate_scenario(scenario, parts.subject)?;
            if previous
                .as_ref()
                .is_some_and(|identity: &WireExecutionIdentity| {
                    identity >= &scenario.metadata.execution
                })
            {
                return Err(
                    "manual scenario judgments must be strictly ordered by execution identity"
                        .to_owned(),
                );
            }
            previous = Some(scenario.metadata.execution.clone());
            let actual_digest = scenario_digest(scenario)?;
            if *declared_digest != &actual_digest {
                return Err(format!(
                    "manual scenario `{}` digest does not match its canonical body",
                    scenario.metadata.execution.scenario_id
                ));
            }
            scenario_digests.push(actual_digest);
            match scenario.judgment {
                WireManualJudgment::Conforms => conforms += 1,
                WireManualJudgment::DoesNotConform => does_not_conform += 1,
            }
        }
        if parts.completion.scenario_digests != scenario_digests {
            return Err(
                "manual completion does not bind the exact ordered scenario digests".to_owned(),
            );
        }
        let selected = u64::try_from(parts.scenarios.len())
            .map_err(|_| "manual scenario count exceeds u64".to_owned())?;
        if parts.completion.counts.selected != selected
            || parts.completion.counts.conforms != conforms
            || parts.completion.counts.does_not_conform != does_not_conform
            || conforms
                .checked_add(does_not_conform)
                .ok_or_else(|| "manual judgment counts overflow u64".to_owned())?
                != selected
        {
            return Err(
                "manual completion counts differ from the exact scenario judgments".to_owned(),
            );
        }
        let payload_bytes =
            crate::evidence::format::encode_canonical_document(&self.records[..parts.run_index])
                .map_err(|error| error.to_string())?;
        let payload_digest = EvidenceDigest::from_bytes(&payload_bytes);
        let run = decoded_run(parts.run)?;
        if run.subject_digest() != &payload_digest
            || run.environment() != parts.subject.target.environment
        {
            return Err(
                "manual run identity does not bind its exact payload and target environment"
                    .to_owned(),
            );
        }
        let run_bytes = crate::evidence::format::encode_canonical_document(
            &self.records[parts.run_index..=parts.run_index],
        )
        .map_err(|error| error.to_string())?;
        if parts.binding.payload_digest != payload_digest
            || parts.binding.run_digest != *run.id()
            || parts.binding.binding_digest != binding_digest(&payload_bytes, &run_bytes)
        {
            return Err(
                "manual outer binding does not cover the exact canonical payload and run"
                    .to_owned(),
            );
        }
        Ok(())
    }
}

pub(super) fn parsed_target(target: &WireTarget) -> Result<ExecutionTarget, String> {
    if target.automation != AutomationMode::Manual.as_str() {
        return Err("canonical manual evidence requires a manual target".to_owned());
    }
    let environment = AcceptanceEnvironment::parse(&target.environment)
        .ok_or_else(|| format!("unknown manual environment `{}`", target.environment))?;
    match (environment, target.platform_target.as_deref()) {
        (AcceptanceEnvironment::Platform, Some(value)) => PlatformTarget::parse(value)
            .map(|target| ExecutionTarget::for_platform(AutomationMode::Manual, target))
            .ok_or_else(|| format!("unknown manual platform target `{value}`")),
        (AcceptanceEnvironment::Platform, None) => {
            Err("manual platform target requires an exact platform".to_owned())
        }
        (_, Some(_)) => {
            Err("manual target forbids a platform outside the platform environment".to_owned())
        }
        (_, None) => Ok(ExecutionTarget::new(AutomationMode::Manual, environment)),
    }
}

pub(super) fn parsed_execution(
    execution: &WireExecutionIdentity,
) -> Result<ScenarioExecutionId, String> {
    let scenario_id = GherkinScenarioId::parse(&execution.scenario_id)
        .map_err(|error| format!("invalid manual scenario ID: {error}"))?;
    match &execution.case_id {
        Some(case_id) => ScenarioCaseId::parse(case_id.clone())
            .map(|case_id| ScenarioExecutionId::outline(scenario_id, case_id))
            .map_err(|error| format!("invalid manual scenario case ID: {error}")),
        None => Ok(ScenarioExecutionId::ordinary(scenario_id)),
    }
}

pub(super) fn parsed_controls(
    metadata: &WireScenarioMetadata,
) -> Result<
    (
        ClockControl,
        RandomnessControl,
        BTreeSet<ScenarioAdapter>,
        BTreeSet<ScenarioCapability>,
    ),
    String,
> {
    let clock = ClockControl::parse_field(&metadata.clock)
        .map_err(|error| format!("invalid manual clock control: {error}"))?;
    let randomness = RandomnessControl::parse_field(&metadata.randomness)
        .map_err(|error| format!("invalid manual randomness control: {error}"))?;
    let adapters = parse_ordered_set(&metadata.adapters, "manual adapter", ScenarioAdapter::parse)?;
    if adapters.is_empty() {
        return Err("manual scenario must declare at least one adapter".to_owned());
    }
    let capabilities = parse_ordered_set(
        &metadata.capabilities,
        "manual capability",
        ScenarioCapability::parse,
    )?;
    Ok((clock, randomness, adapters, capabilities))
}

pub(super) fn decoded_fixture(
    fixture: &WireFixture,
    scenario_id: &str,
) -> Result<(FixtureSourceKind, Vec<FixtureFileIdentity>), String> {
    if fixture.name.is_empty()
        || !fixture
            .name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(format!(
            "manual scenario `{scenario_id}` has invalid fixture name `{}`",
            fixture.name
        ));
    }
    let source_kind = FixtureSourceKind::parse(&fixture.source_kind).ok_or_else(|| {
        format!(
            "manual scenario `{scenario_id}` has unknown fixture source kind `{}`",
            fixture.source_kind
        )
    })?;
    if fixture.files.is_empty() {
        return Err(format!(
            "manual scenario `{scenario_id}` fixture inventory is empty"
        ));
    }
    if !fixture
        .files
        .windows(2)
        .all(|pair| pair[0].relative_path < pair[1].relative_path)
    {
        return Err(format!(
            "manual scenario `{scenario_id}` fixture files are duplicate or out of order"
        ));
    }
    let files = fixture
        .files
        .iter()
        .map(|file| {
            if !valid_relative_path(&file.relative_path) {
                return Err(format!(
                    "manual scenario `{scenario_id}` has invalid fixture path `{}`",
                    file.relative_path
                ));
            }
            if file.permission_mode > 0o7777 {
                return Err(format!(
                    "manual scenario `{scenario_id}` fixture file `{}` has invalid permissions",
                    file.relative_path
                ));
            }
            let contents = crate::evidence::format::decode_canonical_base64(&file.contents_base64)
                .map_err(|error| error.to_string())?;
            if u64::try_from(contents.len()).ok() != Some(file.byte_length)
                || EvidenceDigest::from_bytes(&contents) != file.content_digest
            {
                return Err(format!(
                    "manual scenario `{scenario_id}` fixture file `{}` bytes do not match its \
                     length and digest",
                    file.relative_path
                ));
            }
            Ok(FixtureFileIdentity {
                relative_path: file.relative_path.clone(),
                permission_mode: file.permission_mode,
                byte_length: file.byte_length,
                content_digest: file.content_digest.clone(),
                contents,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    if fixture_content_digest(&files) != fixture.content_digest {
        return Err(format!(
            "manual scenario `{scenario_id}` fixture tree digest does not match its exact files"
        ));
    }
    Ok((source_kind, files))
}

pub(super) fn decoded_artifact(
    artifact: &WireArtifact,
) -> Result<super::super::ManualJudgmentArtifact, String> {
    require_canonical_text(&artifact.locator, "manual judgment artifact locator")?;
    require_canonical_text(&artifact.media_type, "manual judgment artifact media type")?;
    let content = crate::evidence::format::decode_canonical_base64(&artifact.content_base64)
        .map_err(|error| error.to_string())?;
    if content.is_empty() {
        return Err("manual judgment artifact content must not be empty".to_owned());
    }
    if u64::try_from(content.len()).ok() != Some(artifact.byte_length)
        || EvidenceDigest::from_bytes(&content) != artifact.content_digest
    {
        return Err("manual judgment artifact bytes do not match its length and digest".to_owned());
    }
    EvidenceArtifact::new(
        artifact.locator.clone(),
        artifact.media_type.clone(),
        content.clone(),
    )
    .map_err(|error| format!("invalid manual judgment artifact: {error}"))?;
    Ok(super::super::ManualJudgmentArtifact {
        locator: artifact.locator.clone(),
        media_type: artifact.media_type.clone(),
        content,
        content_digest: artifact.content_digest.clone(),
    })
}

pub(super) fn decoded_run(run: &super::WireRun) -> Result<RunIdentity, String> {
    let provenance_json = run.provenance.encode_json();
    RunProvenance::parse_json(&provenance_json)
        .map_err(|error| format!("invalid manual run provenance: {error}"))?;
    let identity = RunIdentity::new(
        run.invocation_id.clone(),
        run.payload_digest.clone(),
        run.executor.clone(),
        run.environment.clone(),
        run.provenance.clone(),
    )
    .map_err(|error| format!("invalid manual run identity: {error}"))?;
    if identity.id() != &run.run_digest {
        return Err("manual run digest does not match its identity fields".to_owned());
    }
    Ok(identity)
}

fn validate_subject(subject: &WireSubject) -> Result<(), String> {
    let target = parsed_target(&subject.target)?;
    require_canonical_text(&subject.repository_revision, "manual repository revision")?;
    if manual_subject_digest(
        target,
        &subject.closed_catalog_digest,
        &subject.feature_corpus_digest,
        &subject.fixture_inventory_digest,
        &subject.repository_revision,
    ) != subject.subject_digest
    {
        return Err("manual subject digest does not match its fields".to_owned());
    }
    Ok(())
}

fn validate_scenario(scenario: &WireScenario, subject: &WireSubject) -> Result<(), String> {
    let execution_id = parsed_execution(&scenario.metadata.execution)?;
    match (execution_id.case_id(), scenario.metadata.case_row_ordinal) {
        (None, None) => {}
        (Some(_), Some(ordinal)) if ordinal > 0 => {}
        _ => {
            return Err(format!(
                "manual execution `{execution_id}` has an invalid outline row ordinal"
            ));
        }
    }
    if scenario.metadata.source_line == 0 {
        return Err(format!(
            "manual execution `{execution_id}` has source line zero"
        ));
    }
    require_relative_path(
        &scenario.metadata.reviewed_source_path,
        "manual reviewed source path",
    )?;
    require_canonical_text(&scenario.metadata.feature, "manual feature name")?;
    require_canonical_text(&scenario.metadata.scenario, "manual scenario name")?;
    if scenario.metadata.automation != AutomationMode::Manual.as_str()
        || scenario.metadata.oracle_class != OracleClass::HumanReview
        || scenario.metadata.oracle_independence != OracleIndependence::IndependentHumanJudgment
    {
        return Err(format!(
            "manual execution `{execution_id}` requires a manual independent human-judgment \
             authority"
        ));
    }
    let metadata_target = parsed_target(&WireTarget {
        automation: scenario.metadata.automation.clone(),
        environment: scenario.metadata.environment.clone(),
        platform_target: scenario.metadata.platform_target.clone(),
    })?;
    let subject_target = parsed_target(&subject.target)?;
    if metadata_target != subject_target {
        return Err(format!(
            "manual execution `{execution_id}` target differs from its subject"
        ));
    }
    let (_, _, adapters, capabilities) = parsed_controls(&scenario.metadata)?;
    let binding_violations = crate::contract::platform_binding_violations(
        metadata_target.environment(),
        metadata_target.platform_target(),
        &adapters,
        &capabilities,
    );
    if !binding_violations.is_empty() {
        return Err(format!(
            "manual execution `{execution_id}` has invalid platform bindings: {}",
            binding_violations.join("; ")
        ));
    }
    validate_authority(scenario, subject, &execution_id)?;
    decoded_fixture(&scenario.fixture, execution_id.scenario_id().as_str())?;
    Ok(())
}

fn validate_authority(
    scenario: &WireScenario,
    subject: &WireSubject,
    execution_id: &ScenarioExecutionId,
) -> Result<(), String> {
    let authority = &scenario.authority;
    if authority.review_status != ScenarioReviewStatus::Approved.as_str() {
        return Err(format!(
            "manual execution `{execution_id}` cannot turn a disputed contract into a judgment"
        ));
    }
    if authority.catalog_digest != subject.closed_catalog_digest
        || authority.feature_corpus_digest != subject.feature_corpus_digest
        || authority.fixture_inventory_digest != subject.fixture_inventory_digest
    {
        return Err(format!(
            "manual execution `{execution_id}` authority differs from its closed subject"
        ));
    }
    require_strict_order(&authority.oracle_observation_ids, "oracle observation IDs")?;
    if authority.oracle_observation_ids.is_empty() {
        return Err(format!(
            "manual execution `{execution_id}` has no oracle observation authority"
        ));
    }
    if !authority
        .negative_control_ids
        .windows(2)
        .all(|pair| pair[0] < pair[1])
    {
        return Err(format!(
            "manual execution `{execution_id}` negative-control IDs are duplicate or out of order"
        ));
    }
    if authority_digest(scenario, execution_id) != authority.authority_digest {
        return Err(format!(
            "manual execution `{execution_id}` authority digest does not match its fields"
        ));
    }
    Ok(())
}

pub(super) fn authority_digest(
    scenario: &WireScenario,
    execution_id: &ScenarioExecutionId,
) -> EvidenceDigest {
    let metadata = &scenario.metadata;
    let authority = &scenario.authority;
    let mut encoded = Vec::new();
    for value in [
        "acacia-scenario-evidence-authority",
        execution_id.scenario_id().as_str(),
        execution_id
            .case_id()
            .map_or("", |case_id| case_id.as_str()),
        metadata.requirement_id.as_str(),
        criticality_name(metadata.criticality),
        metadata.oracle_class.as_str(),
        independence_name(metadata.oracle_independence),
        &metadata.automation,
        &metadata.clock,
        &metadata.randomness,
        &metadata.environment,
        metadata.platform_target.as_deref().unwrap_or(""),
    ] {
        push_text(&mut encoded, value);
    }
    push_count(&mut encoded, metadata.adapters.len());
    for adapter in &metadata.adapters {
        push_text(&mut encoded, adapter);
    }
    push_count(&mut encoded, metadata.capabilities.len());
    for capability in &metadata.capabilities {
        push_text(&mut encoded, capability);
    }
    for value in [
        authority.policy_digest.as_str(),
        &authority.review_status,
        &metadata.reviewed_source_path,
        authority.reviewed_source_digest.as_str(),
        authority.feature_corpus_digest.as_str(),
    ] {
        push_text(&mut encoded, value);
    }
    EvidenceDigest::from_bytes(&encoded)
}

fn parse_ordered_set<T: Copy + Ord>(
    values: &[String],
    label: &str,
    parse: impl Fn(&str) -> Option<T>,
) -> Result<BTreeSet<T>, String> {
    require_strict_order(values, label)?;
    values
        .iter()
        .map(|value| parse(value).ok_or_else(|| format!("unknown {label} `{value}`")))
        .collect()
}

fn require_strict_order<T: Ord>(values: &[T], label: &str) -> Result<(), String> {
    if values.windows(2).all(|pair| pair[0] < pair[1]) {
        Ok(())
    } else {
        Err(format!("{label} are duplicate or out of order"))
    }
}

fn require_nonblank(value: &str, label: &str) -> Result<(), String> {
    if value.trim().is_empty() || value.chars().any(char::is_control) {
        Err(format!("{label} must be nonblank text without controls"))
    } else {
        Ok(())
    }
}

fn require_canonical_text(value: &str, label: &str) -> Result<(), String> {
    require_nonblank(value, label)?;
    if value.trim() != value {
        Err(format!("{label} must use trimmed canonical text"))
    } else {
        Ok(())
    }
}

fn require_relative_path(value: &str, label: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(value);
    if path.is_absolute()
        || path.components().any(|component| {
            matches!(
                component,
                Component::Prefix(_)
                    | Component::RootDir
                    | Component::CurDir
                    | Component::ParentDir
            )
        })
        || path.components().next().is_none()
        || path.to_str() != Some(value)
    {
        Err(format!("{label} must be a canonical relative UTF-8 path"))
    } else {
        Ok(path)
    }
}

fn valid_relative_path(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with('/')
        && !value.ends_with('/')
        && !value.contains('\\')
        && value
            .split('/')
            .all(|component| !component.is_empty() && component != "." && component != "..")
}

const fn criticality_name(value: acacia_validation::RequirementCriticality) -> &'static str {
    match value {
        acacia_validation::RequirementCriticality::Advisory => "advisory",
        acacia_validation::RequirementCriticality::Required => "required",
        acacia_validation::RequirementCriticality::Critical => "critical",
    }
}

const fn independence_name(value: OracleIndependence) -> &'static str {
    match value {
        OracleIndependence::ImplementationCoupled => "implementation-coupled",
        OracleIndependence::IndependentlyDerived => "independently-derived",
        OracleIndependence::ExternalAuthority => "external-authority",
        OracleIndependence::IndependentHumanJudgment => "independent-human-judgment",
    }
}

fn push_count(encoded: &mut Vec<u8>, count: usize) {
    encoded.extend_from_slice(&(count as u64).to_be_bytes());
}

fn push_text(encoded: &mut Vec<u8>, value: &str) {
    push_count(encoded, value.len());
    encoded.extend_from_slice(value.as_bytes());
}

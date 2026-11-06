use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};

use serde::{Deserialize, Deserializer, Serialize, de::Error as _};

use crate::{
    CatalogCompleteness, CatalogValidationError, EvidenceDefinitionId, Requirement, RequirementId,
    ValidationCatalog,
};

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub struct DomainShardId(String);

impl DomainShardId {
    pub fn parse(value: impl Into<String>) -> Result<Self, DomainShardIdError> {
        let value = value.into();
        validate_dotted_id(&value, 2).map_err(|reason| DomainShardIdError {
            value: value.clone(),
            reason,
        })?;
        Ok(Self(value))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for DomainShardId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for DomainShardId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::parse(value).map_err(D::Error::custom)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DomainShardIdError {
    value: String,
    reason: &'static str,
}

impl fmt::Display for DomainShardIdError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "domain shard ID `{}` is invalid: {}",
            self.value, self.reason
        )
    }
}

impl std::error::Error for DomainShardIdError {}

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub struct GherkinScenarioId(String);

impl GherkinScenarioId {
    pub fn parse(value: impl Into<String>) -> Result<Self, GherkinScenarioIdError> {
        let value = value.into();
        let segments = value.split('-').collect::<Vec<_>>();
        let valid = segments.len() >= 3
            && segments.iter().all(|segment| {
                !segment.is_empty()
                    && segment
                        .bytes()
                        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
            })
            && segments.last().is_some_and(|ordinal| {
                ordinal.len() >= 3 && ordinal.bytes().all(|byte| byte.is_ascii_digit())
            })
            && value.as_bytes().first().is_some_and(u8::is_ascii_lowercase);
        if valid {
            Ok(Self(value))
        } else {
            Err(GherkinScenarioIdError { value })
        }
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for GherkinScenarioId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for GherkinScenarioId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::parse(value).map_err(D::Error::custom)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GherkinScenarioIdError {
    value: String,
}

impl fmt::Display for GherkinScenarioIdError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "Gherkin scenario ID `{}` must be lowercase kebab-case with a numeric ordinal suffix",
            self.value
        )
    }
}

impl std::error::Error for GherkinScenarioIdError {}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GherkinScenarioBinding {
    scenario_id: GherkinScenarioId,
    requirement_id: RequirementId,
    evidence_id: EvidenceDefinitionId,
}

impl GherkinScenarioBinding {
    #[must_use]
    pub fn new(
        scenario_id: GherkinScenarioId,
        requirement_id: RequirementId,
        evidence_id: EvidenceDefinitionId,
    ) -> Self {
        Self {
            scenario_id,
            requirement_id,
            evidence_id,
        }
    }

    #[must_use]
    pub fn scenario_id(&self) -> &GherkinScenarioId {
        &self.scenario_id
    }

    #[must_use]
    pub fn requirement_id(&self) -> &RequirementId {
        &self.requirement_id
    }

    #[must_use]
    pub fn evidence_id(&self) -> &EvidenceDefinitionId {
        &self.evidence_id
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ValidationDomainShard {
    shard_id: DomainShardId,
    requirements: Vec<Requirement>,
    gherkin_scenarios: Vec<GherkinScenarioBinding>,
}

impl ValidationDomainShard {
    pub fn new(
        shard_id: DomainShardId,
        requirements: Vec<Requirement>,
        gherkin_scenarios: Vec<GherkinScenarioBinding>,
    ) -> Result<Self, DomainShardValidationError> {
        let shard = Self {
            shard_id,
            requirements,
            gherkin_scenarios,
        };
        shard.validate().map(|()| shard)
    }

    #[must_use]
    pub fn shard_id(&self) -> &DomainShardId {
        &self.shard_id
    }

    #[must_use]
    pub fn requirements(&self) -> &[Requirement] {
        &self.requirements
    }

    #[must_use]
    pub fn gherkin_scenarios(&self) -> &[GherkinScenarioBinding] {
        &self.gherkin_scenarios
    }

    pub fn validate(&self) -> Result<(), DomainShardValidationError> {
        let mut issues = BTreeSet::new();
        if self.requirements.is_empty() {
            issues.insert(DomainShardIssue::EmptyShard);
        }

        let mut requirement_owners = BTreeMap::<&RequirementId, usize>::new();
        let mut evidence_counts = BTreeMap::<&EvidenceDefinitionId, usize>::new();
        let mut evidence_owners =
            BTreeMap::<&EvidenceDefinitionId, BTreeSet<&RequirementId>>::new();
        for requirement in &self.requirements {
            *requirement_owners.entry(&requirement.id).or_default() += 1;
            for evidence in &requirement.evidence {
                *evidence_counts.entry(&evidence.id).or_default() += 1;
                evidence_owners
                    .entry(&evidence.id)
                    .or_default()
                    .insert(&requirement.id);
            }
        }
        for (requirement_id, count) in requirement_owners {
            if count > 1 {
                issues.insert(DomainShardIssue::DuplicateRequirementId {
                    requirement_id: requirement_id.clone(),
                });
            }
        }
        for (evidence_id, count) in evidence_counts {
            if count > 1 {
                issues.insert(DomainShardIssue::DuplicateEvidenceDefinitionId {
                    evidence_id: evidence_id.clone(),
                });
            }
        }

        let mut scenario_counts = BTreeMap::<&GherkinScenarioId, usize>::new();
        for binding in &self.gherkin_scenarios {
            *scenario_counts.entry(&binding.scenario_id).or_default() += 1;
            let requirement = self
                .requirements
                .iter()
                .find(|requirement| requirement.id == binding.requirement_id);
            let Some(requirement) = requirement else {
                issues.insert(DomainShardIssue::UnknownScenarioRequirement {
                    scenario_id: binding.scenario_id.clone(),
                    requirement_id: binding.requirement_id.clone(),
                });
                continue;
            };
            if requirement
                .evidence
                .iter()
                .any(|evidence| evidence.id == binding.evidence_id)
            {
                continue;
            }
            let owners = evidence_owners.get(&binding.evidence_id);
            if let Some(owner) = owners.and_then(|owners| owners.iter().next()) {
                issues.insert(DomainShardIssue::TransplantedScenarioEvidence {
                    scenario_id: binding.scenario_id.clone(),
                    evidence_id: binding.evidence_id.clone(),
                    declared_requirement: binding.requirement_id.clone(),
                    owning_requirement: (*owner).clone(),
                });
            } else {
                issues.insert(DomainShardIssue::UnknownScenarioEvidence {
                    scenario_id: binding.scenario_id.clone(),
                    evidence_id: binding.evidence_id.clone(),
                });
            }
        }
        for (scenario_id, count) in scenario_counts {
            if count > 1 {
                issues.insert(DomainShardIssue::DuplicateScenarioId {
                    scenario_id: scenario_id.clone(),
                });
            }
        }

        if issues.is_empty() {
            Ok(())
        } else {
            Err(DomainShardValidationError {
                issues: issues.into_iter().collect(),
            })
        }
    }

    pub fn canonical_bytes(&self) -> Result<Vec<u8>, DomainShardValidationError> {
        self.validate()?;
        let mut canonical = self.clone();
        canonical
            .requirements
            .sort_by(|left, right| left.id.cmp(&right.id));
        for requirement in &mut canonical.requirements {
            requirement.sources.sort_by_cached_key(|source| {
                serde_json::to_vec(source)
                    .expect("source provenance contains only JSON-serializable fields")
            });
            requirement
                .oracles
                .sort_by(|left, right| left.id.cmp(&right.id));
            requirement
                .evidence
                .sort_by(|left, right| left.id.cmp(&right.id));
        }
        canonical.gherkin_scenarios.sort_by(|left, right| {
            (&left.scenario_id, &left.requirement_id, &left.evidence_id).cmp(&(
                &right.scenario_id,
                &right.requirement_id,
                &right.evidence_id,
            ))
        });
        Ok(serde_json::to_vec(&canonical)
            .expect("a validated domain shard contains only JSON-serializable fields"))
    }

    pub fn parse_canonical(bytes: &[u8]) -> Result<Self, DomainShardParseError> {
        let shard = serde_json::from_slice::<Self>(bytes)
            .map_err(|error| DomainShardParseError::Json(error.to_string()))?;
        let canonical = shard
            .canonical_bytes()
            .map_err(DomainShardParseError::Validation)?;
        if canonical != bytes {
            return Err(DomainShardParseError::NonCanonical);
        }
        Ok(shard)
    }
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum DomainShardIssue {
    EmptyShard,
    DuplicateRequirementId {
        requirement_id: RequirementId,
    },
    DuplicateEvidenceDefinitionId {
        evidence_id: EvidenceDefinitionId,
    },
    DuplicateScenarioId {
        scenario_id: GherkinScenarioId,
    },
    UnknownScenarioRequirement {
        scenario_id: GherkinScenarioId,
        requirement_id: RequirementId,
    },
    UnknownScenarioEvidence {
        scenario_id: GherkinScenarioId,
        evidence_id: EvidenceDefinitionId,
    },
    TransplantedScenarioEvidence {
        scenario_id: GherkinScenarioId,
        evidence_id: EvidenceDefinitionId,
        declared_requirement: RequirementId,
        owning_requirement: RequirementId,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DomainShardValidationError {
    issues: Vec<DomainShardIssue>,
}

impl DomainShardValidationError {
    #[must_use]
    pub fn issues(&self) -> &[DomainShardIssue] {
        &self.issues
    }
}

impl fmt::Display for DomainShardValidationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "validation domain shard contains {} issue(s)",
            self.issues.len()
        )
    }
}

impl std::error::Error for DomainShardValidationError {}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DomainShardParseError {
    Json(String),
    Validation(DomainShardValidationError),
    NonCanonical,
}

impl fmt::Display for DomainShardParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(error) => write!(formatter, "invalid domain shard JSON: {error}"),
            Self::Validation(error) => error.fmt(formatter),
            Self::NonCanonical => {
                formatter.write_str("domain shard does not use canonical byte encoding")
            }
        }
    }
}

impl std::error::Error for DomainShardParseError {}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum DomainShardMergeIssue {
    DuplicateShardId {
        shard_id: DomainShardId,
    },
    DuplicateRequirementId {
        requirement_id: RequirementId,
        shards: Vec<DomainShardId>,
    },
    DuplicateEvidenceDefinitionId {
        evidence_id: EvidenceDefinitionId,
        shards: Vec<DomainShardId>,
    },
    DuplicateScenarioId {
        scenario_id: GherkinScenarioId,
        shards: Vec<DomainShardId>,
    },
}

#[derive(Debug)]
pub enum DomainShardMergeError {
    InvalidShard {
        shard_id: DomainShardId,
        source: DomainShardValidationError,
    },
    MergeIssues(Vec<DomainShardMergeIssue>),
    Catalog(CatalogValidationError),
}

impl fmt::Display for DomainShardMergeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidShard { shard_id, source } => {
                write!(formatter, "domain shard `{shard_id}` is invalid: {source}")
            }
            Self::MergeIssues(issues) => write!(
                formatter,
                "domain shard merge contains {} duplicate identity issue(s)",
                issues.len()
            ),
            Self::Catalog(error) => write!(formatter, "merged domain catalog is invalid: {error}"),
        }
    }
}

impl std::error::Error for DomainShardMergeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidShard { source, .. } => Some(source),
            Self::Catalog(error) => Some(error),
            Self::MergeIssues(_) => None,
        }
    }
}

pub fn merge_domain_shards(
    scope: impl Into<String>,
    completeness: CatalogCompleteness,
    mut shards: Vec<ValidationDomainShard>,
) -> Result<ValidationCatalog, DomainShardMergeError> {
    shards.sort_by(|left, right| left.shard_id.cmp(&right.shard_id));
    for shard in &shards {
        shard
            .validate()
            .map_err(|source| DomainShardMergeError::InvalidShard {
                shard_id: shard.shard_id.clone(),
                source,
            })?;
    }

    let mut issues = BTreeSet::new();
    let mut shard_counts = BTreeMap::<&DomainShardId, usize>::new();
    let mut requirement_shards = BTreeMap::<&RequirementId, BTreeSet<&DomainShardId>>::new();
    let mut evidence_shards = BTreeMap::<&EvidenceDefinitionId, BTreeSet<&DomainShardId>>::new();
    let mut scenario_shards = BTreeMap::<&GherkinScenarioId, BTreeSet<&DomainShardId>>::new();
    for shard in &shards {
        *shard_counts.entry(&shard.shard_id).or_default() += 1;
        for requirement in &shard.requirements {
            requirement_shards
                .entry(&requirement.id)
                .or_default()
                .insert(&shard.shard_id);
            for evidence in &requirement.evidence {
                evidence_shards
                    .entry(&evidence.id)
                    .or_default()
                    .insert(&shard.shard_id);
            }
        }
        for scenario in &shard.gherkin_scenarios {
            scenario_shards
                .entry(&scenario.scenario_id)
                .or_default()
                .insert(&shard.shard_id);
        }
    }
    for (shard_id, count) in shard_counts {
        if count > 1 {
            issues.insert(DomainShardMergeIssue::DuplicateShardId {
                shard_id: shard_id.clone(),
            });
        }
    }
    for (requirement_id, owners) in requirement_shards {
        if owners.len() > 1 {
            issues.insert(DomainShardMergeIssue::DuplicateRequirementId {
                requirement_id: requirement_id.clone(),
                shards: owners.into_iter().cloned().collect(),
            });
        }
    }
    for (evidence_id, owners) in evidence_shards {
        if owners.len() > 1 {
            issues.insert(DomainShardMergeIssue::DuplicateEvidenceDefinitionId {
                evidence_id: evidence_id.clone(),
                shards: owners.into_iter().cloned().collect(),
            });
        }
    }
    for (scenario_id, owners) in scenario_shards {
        if owners.len() > 1 {
            issues.insert(DomainShardMergeIssue::DuplicateScenarioId {
                scenario_id: scenario_id.clone(),
                shards: owners.into_iter().cloned().collect(),
            });
        }
    }
    if !issues.is_empty() {
        return Err(DomainShardMergeError::MergeIssues(
            issues.into_iter().collect(),
        ));
    }

    let requirements = shards
        .into_iter()
        .flat_map(|shard| shard.requirements)
        .collect();
    let catalog = ValidationCatalog {
        scope: scope.into(),
        completeness,
        requirements,
    };
    catalog.validate().map_err(DomainShardMergeError::Catalog)?;
    Ok(catalog)
}

fn validate_dotted_id(value: &str, minimum_segments: usize) -> Result<(), &'static str> {
    let segments = value.split('.').collect::<Vec<_>>();
    if segments.len() < minimum_segments {
        return Err("too few dotted segments");
    }
    for segment in segments {
        let bytes = segment.as_bytes();
        if bytes.is_empty() {
            return Err("an ID segment is empty");
        }
        if !bytes[0].is_ascii_lowercase() && !bytes[0].is_ascii_digit() {
            return Err("a segment does not begin with a lowercase letter or digit");
        }
        if !bytes[bytes.len() - 1].is_ascii_lowercase() && !bytes[bytes.len() - 1].is_ascii_digit()
        {
            return Err("a segment does not end with a lowercase letter or digit");
        }
        if !bytes
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
        {
            return Err("an ID segment contains a noncanonical character");
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/domain_shard/mod.rs"]
mod tests;

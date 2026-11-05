use std::fmt;

use super::{
    CompletenessInputError, CompletenessInventory, CompletenessSubject, ConfigurationIdentity,
    WorkspaceSubject, validated_label,
};
use crate::EvidenceDigest;

impl CompletenessInventory {
    pub fn validate(&self) -> Result<(), CompletenessInputError> {
        for subject in self
            .workspace_subjects
            .iter()
            .chain(self.coverage.iter().map(|mapping| &mapping.subject))
        {
            validate_workspace_subject(subject)?;
        }
        for configuration in &self.configurations {
            validate_configuration(&configuration.identity)?;
        }
        for exclusion in &self.exclusions {
            match &exclusion.subject {
                CompletenessSubject::Workspace(subject) => validate_workspace_subject(subject)?,
                CompletenessSubject::Configuration(configuration) => {
                    validate_configuration(configuration)?
                }
            }
        }
        Ok(())
    }

    pub fn canonical_bytes(&self) -> Result<Vec<u8>, CompletenessInputError> {
        self.validate()?;
        let mut canonical = self.clone();
        canonical.workspace_subjects.sort();
        for mapping in &mut canonical.coverage {
            mapping.evidence_ids.sort();
        }
        canonical.coverage.sort_by(|left, right| {
            (&left.subject, &left.evidence_ids).cmp(&(&right.subject, &right.evidence_ids))
        });
        canonical
            .configurations
            .sort_by(|left, right| left.identity.cmp(&right.identity));
        canonical.evidence.sort_by(|left, right| {
            (&left.id, &left.requirement_id).cmp(&(&right.id, &right.requirement_id))
        });
        canonical.exclusions.sort_by(|left, right| {
            (&left.subject, &left.rationale).cmp(&(&right.subject, &right.rationale))
        });
        Ok(serde_json::to_vec(&canonical)
            .expect("a validated completeness inventory contains only JSON-serializable values"))
    }

    pub fn encode_json(&self) -> Result<String, CompletenessInputError> {
        let bytes = self.canonical_bytes()?;
        Ok(String::from_utf8(bytes)
            .expect("serde_json always serializes a completeness inventory as valid UTF-8"))
    }

    pub fn digest(&self) -> Result<EvidenceDigest, CompletenessInputError> {
        self.canonical_bytes()
            .map(|bytes| EvidenceDigest::from_bytes(&bytes))
    }

    pub fn parse_json(encoded: &str) -> Result<Self, CompletenessInventoryParseError> {
        let parsed =
            serde_json::from_str::<Self>(encoded).map_err(CompletenessInventoryParseError::Json)?;
        let canonical = parsed
            .encode_json()
            .map_err(CompletenessInventoryParseError::Input)?;
        if canonical != encoded {
            return Err(CompletenessInventoryParseError::Noncanonical);
        }
        Ok(parsed)
    }
}

#[derive(Debug)]
pub enum CompletenessInventoryParseError {
    Json(serde_json::Error),
    Input(CompletenessInputError),
    Noncanonical,
}

impl fmt::Display for CompletenessInventoryParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(error) => write!(formatter, "invalid completeness inventory JSON: {error}"),
            Self::Input(error) => error.fmt(formatter),
            Self::Noncanonical => {
                formatter.write_str("completeness inventory JSON is not canonically encoded")
            }
        }
    }
}

impl std::error::Error for CompletenessInventoryParseError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Json(error) => Some(error),
            Self::Input(error) => Some(error),
            Self::Noncanonical => None,
        }
    }
}

fn validate_workspace_subject(subject: &WorkspaceSubject) -> Result<(), CompletenessInputError> {
    validated_label("package", subject.package().to_owned())?;
    if let Some(target) = subject.target_name() {
        validated_label("target", target.to_owned())?;
    }
    if let Some(target_kind) = subject.target_kind() {
        validated_label("target kind", target_kind.to_owned())?;
    }
    if let Some(target_class) = subject.target_class() {
        validated_label("target class", target_class.to_owned())?;
    }
    Ok(())
}

fn validate_configuration(
    configuration: &ConfigurationIdentity,
) -> Result<(), CompletenessInputError> {
    validated_label("package", configuration.package.clone())?;
    validated_label("target", configuration.target.clone())?;
    validated_label("configuration", configuration.configuration.clone())?;
    Ok(())
}

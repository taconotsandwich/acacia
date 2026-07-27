use std::fmt;

use crate::{CatalogCompleteness, CatalogValidationError, EvidenceDigest, ValidationCatalog};

#[derive(Debug)]
pub enum CatalogParseError {
    Json(serde_json::Error),
    Validation(CatalogValidationError),
    Noncanonical,
}

impl fmt::Display for CatalogParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(error) => write!(formatter, "invalid validation catalog JSON: {error}"),
            Self::Validation(error) => error.fmt(formatter),
            Self::Noncanonical => {
                formatter.write_str("validation catalog JSON is not canonically encoded")
            }
        }
    }
}

impl std::error::Error for CatalogParseError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Json(error) => Some(error),
            Self::Validation(error) => Some(error),
            Self::Noncanonical => None,
        }
    }
}

impl ValidationCatalog {
    pub fn canonical_bytes(&self) -> Result<Vec<u8>, crate::CatalogValidationError> {
        self.validate()?;
        let mut canonical = self.clone();
        canonical
            .requirements
            .sort_by(|left, right| left.id.cmp(&right.id));
        for requirement in &mut canonical.requirements {
            requirement.sources.sort_by(|left, right| {
                (
                    left.origin.as_str(),
                    left.revision.as_str(),
                    left.document.as_str(),
                    left.locator.as_str(),
                )
                    .cmp(&(
                        right.origin.as_str(),
                        right.revision.as_str(),
                        right.document.as_str(),
                        right.locator.as_str(),
                    ))
            });
            requirement
                .oracles
                .sort_by(|left, right| left.id.cmp(&right.id));
            requirement
                .evidence
                .sort_by(|left, right| left.id.cmp(&right.id));
            requirement
                .negative_controls
                .sort_by(|left, right| left.id.cmp(&right.id));
        }
        if let CatalogCompleteness::Complete { inventory } = &mut canonical.completeness {
            inventory.expected_requirement_ids.sort();
        }
        Ok(serde_json::to_vec(&canonical)
            .expect("a validated catalog contains only JSON-serializable values"))
    }

    pub fn digest(&self) -> Result<EvidenceDigest, crate::CatalogValidationError> {
        self.canonical_bytes()
            .map(|bytes| EvidenceDigest::from_bytes(&bytes))
    }

    pub fn encode_json(&self) -> Result<String, CatalogValidationError> {
        let bytes = self.canonical_bytes()?;
        Ok(
            String::from_utf8(bytes)
                .expect("serde_json always serializes a catalog as valid UTF-8"),
        )
    }

    pub fn parse_json(encoded: &str) -> Result<Self, CatalogParseError> {
        let parsed = serde_json::from_str::<Self>(encoded).map_err(CatalogParseError::Json)?;
        let canonical = parsed
            .encode_json()
            .map_err(CatalogParseError::Validation)?;
        if canonical != encoded {
            return Err(CatalogParseError::Noncanonical);
        }
        Ok(parsed)
    }
}

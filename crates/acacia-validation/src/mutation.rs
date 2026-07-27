use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{evidence_digest::canonical_digest, EvidenceDigest};

const ENCODING_HEADER: &str = "acacia-mutation-evidence\tschema=source-oracle-sha256-v1";
const ENCODED_LINE_COUNT: usize = 6;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum MutationOutcome {
    Caught,
    Survived,
    Timeout,
    Unviable,
}

impl MutationOutcome {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Caught => "caught",
            Self::Survived => "survived",
            Self::Timeout => "timeout",
            Self::Unviable => "unviable",
        }
    }

    #[must_use]
    pub const fn counts_as_detection(self) -> bool {
        matches!(self, Self::Caught)
    }

    fn parse(value: &str) -> Result<Self, MutationEvidenceError> {
        match value {
            "caught" => Ok(Self::Caught),
            "survived" => Ok(Self::Survived),
            "timeout" => Ok(Self::Timeout),
            "unviable" => Ok(Self::Unviable),
            _ => Err(MutationEvidenceError::InvalidEncoding(format!(
                "unknown mutation outcome `{value}`"
            ))),
        }
    }
}

impl fmt::Display for MutationOutcome {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExpiredMutationInput {
    Source,
    OracleInput,
    SourceAndOracleInput,
}

impl ExpiredMutationInput {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::OracleInput => "oracle-input",
            Self::SourceAndOracleInput => "source-and-oracle-input",
        }
    }
}

impl fmt::Display for ExpiredMutationInput {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum MutationEvidenceError {
    InvalidMutationId {
        value: String,
    },
    InvalidDigest {
        field: &'static str,
        value: String,
    },
    DigestMismatch {
        declared: EvidenceDigest,
        expected: EvidenceDigest,
    },
    Expired {
        changed: ExpiredMutationInput,
    },
    InvalidEncoding(String),
}

impl fmt::Display for MutationEvidenceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidMutationId { value } => write!(
                formatter,
                "mutation ID `{value}` must be canonical lowercase dot/kebab-case"
            ),
            Self::InvalidDigest { field, value } => {
                write!(
                    formatter,
                    "mutation evidence {field} digest `{value}` is invalid"
                )
            }
            Self::DigestMismatch { declared, expected } => write!(
                formatter,
                "mutation evidence digest mismatch: declared {declared}, expected {expected}"
            ),
            Self::Expired { changed } => write!(
                formatter,
                "mutation evidence expired because its bound {changed} changed"
            ),
            Self::InvalidEncoding(message) => {
                write!(formatter, "invalid mutation evidence encoding: {message}")
            }
        }
    }
}

impl std::error::Error for MutationEvidenceError {}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MutationEvidence {
    digest: EvidenceDigest,
    mutation_id: String,
    source_digest: EvidenceDigest,
    oracle_input_digest: EvidenceDigest,
    outcome: MutationOutcome,
}

impl MutationEvidence {
    pub fn new(
        mutation_id: impl Into<String>,
        source_digest: EvidenceDigest,
        oracle_input_digest: EvidenceDigest,
        outcome: MutationOutcome,
    ) -> Result<Self, MutationEvidenceError> {
        let mut evidence = Self {
            digest: EvidenceDigest::from_bytes(&[]),
            mutation_id: mutation_id.into(),
            source_digest,
            oracle_input_digest,
            outcome,
        };
        evidence.digest = evidence.expected_digest();
        evidence.validate()?;
        Ok(evidence)
    }

    #[must_use]
    pub fn digest(&self) -> &EvidenceDigest {
        &self.digest
    }

    #[must_use]
    pub fn mutation_id(&self) -> &str {
        &self.mutation_id
    }

    #[must_use]
    pub fn source_digest(&self) -> &EvidenceDigest {
        &self.source_digest
    }

    #[must_use]
    pub fn oracle_input_digest(&self) -> &EvidenceDigest {
        &self.oracle_input_digest
    }

    #[must_use]
    pub const fn outcome(&self) -> MutationOutcome {
        self.outcome
    }

    #[must_use]
    pub const fn counts_as_detection(&self) -> bool {
        self.outcome.counts_as_detection()
    }

    pub fn validate(&self) -> Result<(), MutationEvidenceError> {
        validate_mutation_id(&self.mutation_id)?;
        validate_digest("source", &self.source_digest)?;
        validate_digest("oracle input", &self.oracle_input_digest)?;
        validate_digest("evidence", &self.digest)?;
        let expected = self.expected_digest();
        if self.digest != expected {
            return Err(MutationEvidenceError::DigestMismatch {
                declared: self.digest.clone(),
                expected,
            });
        }
        Ok(())
    }

    pub fn validate_current_inputs(
        &self,
        source_digest: &EvidenceDigest,
        oracle_input_digest: &EvidenceDigest,
    ) -> Result<(), MutationEvidenceError> {
        self.validate()?;
        validate_digest("current source", source_digest)?;
        validate_digest("current oracle input", oracle_input_digest)?;

        let source_changed = source_digest != &self.source_digest;
        let oracle_changed = oracle_input_digest != &self.oracle_input_digest;
        let changed = match (source_changed, oracle_changed) {
            (false, false) => return Ok(()),
            (true, false) => ExpiredMutationInput::Source,
            (false, true) => ExpiredMutationInput::OracleInput,
            (true, true) => ExpiredMutationInput::SourceAndOracleInput,
        };
        Err(MutationEvidenceError::Expired { changed })
    }

    #[must_use]
    pub fn encode(&self) -> String {
        format!(
            "{ENCODING_HEADER}\nmutation\t{}\nsource\t{}\noracle-input\t{}\noutcome\t{}\ndigest\t{}\n",
            self.mutation_id,
            self.source_digest,
            self.oracle_input_digest,
            self.outcome,
            self.digest,
        )
    }

    pub fn parse(encoded: &str) -> Result<Self, MutationEvidenceError> {
        if !encoded.ends_with('\n') {
            return Err(MutationEvidenceError::InvalidEncoding(
                "record must end with exactly one newline".to_owned(),
            ));
        }
        if encoded.contains('\r') {
            return Err(MutationEvidenceError::InvalidEncoding(
                "carriage returns are not canonical".to_owned(),
            ));
        }
        let body = encoded
            .strip_suffix('\n')
            .expect("the trailing newline was checked");
        let lines = body.split('\n').collect::<Vec<_>>();
        let [header, mutation, source, oracle_input, outcome, digest] = lines.as_slice() else {
            return Err(MutationEvidenceError::InvalidEncoding(format!(
                "record must contain exactly {ENCODED_LINE_COUNT} lines"
            )));
        };
        if *header != ENCODING_HEADER {
            return Err(MutationEvidenceError::InvalidEncoding(format!(
                "expected header `{ENCODING_HEADER}`"
            )));
        }

        let mutation_id = parse_field(mutation, "mutation")?;
        let source_digest = parse_digest_field(source, "source", "source")?;
        let oracle_input_digest = parse_digest_field(oracle_input, "oracle-input", "oracle input")?;
        let outcome = MutationOutcome::parse(parse_field(outcome, "outcome")?)?;
        let declared_digest = parse_digest_field(digest, "digest", "evidence")?;

        let mut evidence = Self::new(mutation_id, source_digest, oracle_input_digest, outcome)?;
        if declared_digest != evidence.digest {
            return Err(MutationEvidenceError::DigestMismatch {
                declared: declared_digest,
                expected: evidence.digest,
            });
        }
        evidence.digest = declared_digest;
        if evidence.encode() != encoded {
            return Err(MutationEvidenceError::InvalidEncoding(
                "record does not use canonical byte encoding".to_owned(),
            ));
        }
        Ok(evidence)
    }

    fn expected_digest(&self) -> EvidenceDigest {
        canonical_digest(
            "acacia-validation-mutation-evidence",
            [
                self.mutation_id.as_bytes(),
                self.source_digest.as_str().as_bytes(),
                self.oracle_input_digest.as_str().as_bytes(),
                self.outcome.as_str().as_bytes(),
            ],
        )
    }
}

fn validate_mutation_id(value: &str) -> Result<(), MutationEvidenceError> {
    let valid = value.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && value.split(['.', '-']).all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        });
    if valid {
        Ok(())
    } else {
        Err(MutationEvidenceError::InvalidMutationId {
            value: value.to_owned(),
        })
    }
}

fn validate_digest(
    field: &'static str,
    digest: &EvidenceDigest,
) -> Result<(), MutationEvidenceError> {
    EvidenceDigest::parse(digest.as_str())
        .map(|_| ())
        .map_err(|_| MutationEvidenceError::InvalidDigest {
            field,
            value: digest.as_str().to_owned(),
        })
}

fn parse_digest_field(
    line: &str,
    name: &'static str,
    digest_field: &'static str,
) -> Result<EvidenceDigest, MutationEvidenceError> {
    let value = parse_field(line, name)?;
    EvidenceDigest::parse(value).map_err(|_| MutationEvidenceError::InvalidDigest {
        field: digest_field,
        value: value.to_owned(),
    })
}

fn parse_field<'a>(line: &'a str, name: &'static str) -> Result<&'a str, MutationEvidenceError> {
    line.strip_prefix(name)
        .and_then(|remainder| remainder.strip_prefix('\t'))
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            MutationEvidenceError::InvalidEncoding(format!(
                "expected nonempty `{name}` field in canonical order"
            ))
        })
}

#[cfg(test)]
mod tests;

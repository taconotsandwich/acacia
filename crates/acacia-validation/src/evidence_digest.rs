use std::fmt::{self, Write as _};

use serde::{Deserialize, Deserializer, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    evidence_error::{EvidenceValidationError, finish_validation},
    evidence_validation::validate_digest,
};

const DIGEST_PREFIX: &str = "sha256:";
const SHA256_HEX_LEN: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct EvidenceDigest(pub(crate) String);

impl EvidenceDigest {
    pub fn from_bytes(bytes: &[u8]) -> Self {
        let digest = Sha256::digest(bytes);
        format_digest(digest.as_slice())
    }

    pub fn parse(value: impl Into<String>) -> Result<Self, EvidenceValidationError> {
        let digest = Self(value.into());
        let mut issues = Vec::new();
        validate_digest(&digest, "digest", None, None, &mut issues);
        finish_validation(issues).map(|()| digest)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for EvidenceDigest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for EvidenceDigest {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::parse(value).map_err(serde::de::Error::custom)
    }
}

pub(crate) fn is_well_formed(digest: &EvidenceDigest) -> bool {
    digest.0.strip_prefix(DIGEST_PREFIX).is_some_and(|hex| {
        hex.len() == SHA256_HEX_LEN
            && hex
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}

pub(crate) fn canonical_digest<'a>(
    domain: &str,
    fields: impl IntoIterator<Item = &'a [u8]>,
) -> EvidenceDigest {
    let mut hasher = Sha256::new();
    update_length_prefixed(&mut hasher, domain.as_bytes());
    for field in fields {
        update_length_prefixed(&mut hasher, field);
    }
    let digest = hasher.finalize();
    format_digest(digest.as_slice())
}

fn update_length_prefixed(hasher: &mut Sha256, value: &[u8]) {
    hasher.update((value.len() as u64).to_be_bytes());
    hasher.update(value);
}

fn format_digest(bytes: &[u8]) -> EvidenceDigest {
    let mut value = String::with_capacity(DIGEST_PREFIX.len() + bytes.len() * 2);
    value.push_str(DIGEST_PREFIX);
    for byte in bytes {
        write!(&mut value, "{byte:02x}").expect("writing to a string cannot fail");
    }
    EvidenceDigest(value)
}

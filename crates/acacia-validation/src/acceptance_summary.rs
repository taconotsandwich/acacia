use serde::{Deserialize, Serialize};

use crate::EvidenceDigest;

/// The reviewed acceptance corpus as the formal catalog binds it: the digest
/// of its acceptance catalog, the digest of its feature corpus, and how many
/// approved definitions expand to how many executions.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AcceptanceSummary {
    pub acceptance_digest: EvidenceDigest,
    pub feature_corpus_digest: EvidenceDigest,
    pub definitions: usize,
    pub executions: usize,
}

#[cfg(test)]
#[path = "tests/acceptance_summary/mod.rs"]
mod tests;

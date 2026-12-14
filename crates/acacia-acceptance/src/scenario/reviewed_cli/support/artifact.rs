use serde::{Deserialize, Serialize};

use crate::executable_artifact::ContentDigest;

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::scenario) struct PlatformFileArtifact {
    pub path: String,
    pub byte_length: u64,
    pub digest: ContentDigest,
}

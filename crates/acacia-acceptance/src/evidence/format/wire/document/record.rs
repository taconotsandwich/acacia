use acacia_validation::EvidenceDigest;
use serde::{Deserialize, Serialize};

use super::{WireCompletion, WireRun, WireSubject};
use crate::evidence::format::wire::scenario::WireScenarioBody;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::evidence::format::wire) struct WireBinding {
    pub(in crate::evidence::format::wire) payload_digest: EvidenceDigest,
    pub(in crate::evidence::format::wire) run_digest: EvidenceDigest,
    pub(in crate::evidence::format::wire) binding_digest: EvidenceDigest,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "record", rename_all = "kebab-case", deny_unknown_fields)]
pub(super) enum WireRecord {
    Schema {
        schema: String,
    },
    Subject {
        subject: WireSubject,
    },
    Scenario {
        scenario_digest: EvidenceDigest,
        scenario: Box<WireScenarioBody>,
    },
    Completion {
        completion: WireCompletion,
    },
    Run {
        run: WireRun,
    },
    Binding {
        binding: WireBinding,
    },
}

pub(super) struct WireParts<'a> {
    pub(super) subject: &'a WireSubject,
    pub(super) scenarios: Vec<(&'a EvidenceDigest, &'a WireScenarioBody)>,
    pub(super) completion: &'a WireCompletion,
    pub(super) run: &'a WireRun,
    pub(super) binding: &'a WireBinding,
    pub(super) run_index: usize,
}

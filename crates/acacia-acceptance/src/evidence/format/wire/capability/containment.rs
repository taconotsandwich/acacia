use serde::{Deserialize, Serialize};

use super::require_text;
use crate::{ProcessContainmentBackend, ProcessContainmentGuarantee};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(in crate::evidence::format::wire) enum WireProcessContainmentGuarantee {
    CompleteDescendantTree,
    ProcessGroupOnly,
}

impl From<ProcessContainmentGuarantee> for WireProcessContainmentGuarantee {
    fn from(value: ProcessContainmentGuarantee) -> Self {
        match value {
            ProcessContainmentGuarantee::CompleteDescendantTree => Self::CompleteDescendantTree,
            ProcessContainmentGuarantee::ProcessGroupOnly => Self::ProcessGroupOnly,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(in crate::evidence::format::wire) enum WireProcessContainmentBackend {
    WindowsJobObject,
    UnixProcessGroup,
    Unsupported,
}

impl From<ProcessContainmentBackend> for WireProcessContainmentBackend {
    fn from(value: ProcessContainmentBackend) -> Self {
        match value {
            ProcessContainmentBackend::WindowsJobObject => Self::WindowsJobObject,
            ProcessContainmentBackend::UnixProcessGroup => Self::UnixProcessGroup,
            ProcessContainmentBackend::Unsupported => Self::Unsupported,
        }
    }
}

pub(super) fn validate_containment_facts(
    expected: WireProcessContainmentGuarantee,
    observed: Option<WireProcessContainmentGuarantee>,
    backend: WireProcessContainmentBackend,
    owner_identity: &str,
) -> Result<(), String> {
    if expected != WireProcessContainmentGuarantee::CompleteDescendantTree {
        return Err("containment expected guarantee is not complete-descendant-tree".to_owned());
    }
    let consistent = matches!(
        (observed, backend),
        (
            Some(WireProcessContainmentGuarantee::CompleteDescendantTree),
            WireProcessContainmentBackend::WindowsJobObject
        ) | (
            Some(WireProcessContainmentGuarantee::ProcessGroupOnly),
            WireProcessContainmentBackend::UnixProcessGroup
        ) | (None, WireProcessContainmentBackend::Unsupported)
    );
    if !consistent {
        return Err("containment observed guarantee and backend disagree".to_owned());
    }
    require_text(owner_identity, "containment owner identity")
}

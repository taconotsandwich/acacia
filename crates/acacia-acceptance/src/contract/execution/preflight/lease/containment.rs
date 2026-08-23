use std::rc::Rc;

use acacia_process_supervisor::{ProcessContainment, ProcessContainmentGuarantee};

use super::{CapabilityLeaseOwner, CapabilityProbeFacts, CapabilityProbeLease};
use crate::contract::ScenarioCapability;

pub const COMPLETE_DESCENDANT_CONTAINMENT_OWNER_ID: &str =
    "acacia-process-supervisor/process-containment";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProcessContainmentBackend {
    WindowsJobObject,
    UnixProcessGroup,
    Unsupported,
}

impl ProcessContainmentBackend {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::WindowsJobObject => "windows-job-object",
            Self::UnixProcessGroup => "unix-process-group",
            Self::Unsupported => "unsupported",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompleteDescendantContainmentFacts {
    expected: ProcessContainmentGuarantee,
    observed: Option<ProcessContainmentGuarantee>,
    backend: ProcessContainmentBackend,
    owner_identity: String,
}

impl CompleteDescendantContainmentFacts {
    pub fn new(
        expected: ProcessContainmentGuarantee,
        observed: Option<ProcessContainmentGuarantee>,
        backend: ProcessContainmentBackend,
        owner_identity: impl Into<String>,
    ) -> Result<Self, String> {
        let facts = Self {
            expected,
            observed,
            backend,
            owner_identity: owner_identity.into(),
        };
        facts.validate()?;
        Ok(facts)
    }

    #[must_use]
    pub const fn expected(&self) -> ProcessContainmentGuarantee {
        self.expected
    }

    #[must_use]
    pub const fn observed(&self) -> Option<ProcessContainmentGuarantee> {
        self.observed
    }

    #[must_use]
    pub const fn backend(&self) -> ProcessContainmentBackend {
        self.backend
    }

    #[must_use]
    pub fn owner_identity(&self) -> &str {
        &self.owner_identity
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        if self.observed.is_some() && self.observed != Some(self.expected) {
            return Err("containment expected and observed guarantees disagree".to_owned());
        }
        let valid_backend = matches!(
            (self.observed, self.backend),
            (
                Some(ProcessContainmentGuarantee::CompleteDescendantTree),
                ProcessContainmentBackend::WindowsJobObject
            ) | (
                Some(ProcessContainmentGuarantee::ProcessGroupOnly),
                ProcessContainmentBackend::UnixProcessGroup
            ) | (None, ProcessContainmentBackend::Unsupported)
        );
        if !valid_backend {
            return Err(
                "complete-descendant-containment observed guarantee and backend disagree"
                    .to_owned(),
            );
        }
        if self.owner_identity.trim().is_empty()
            || self.owner_identity.trim() != self.owner_identity
        {
            return Err("containment owner identity must be nonempty trimmed text".to_owned());
        }
        Ok(())
    }

    #[must_use]
    pub const fn is_complete(&self) -> bool {
        matches!(
            self.observed,
            Some(ProcessContainmentGuarantee::CompleteDescendantTree)
        )
    }
}

pub(super) struct CompleteDescendantContainmentOwner {
    facts: CompleteDescendantContainmentFacts,
    observe_host: Rc<dyn Fn() -> Option<ProcessContainmentGuarantee>>,
}

impl CompleteDescendantContainmentOwner {
    fn validate(&self, facts: &CompleteDescendantContainmentFacts) -> Result<(), String> {
        facts.validate()?;
        if &self.facts != facts {
            return Err(
                "complete-descendant-containment facts do not match the retained owner".to_owned(),
            );
        }
        let observed = (self.observe_host)();
        if observed != facts.observed() {
            return Err(format!(
                "complete-descendant-containment guarantee drifted from {:?} to {observed:?}",
                facts.observed()
            ));
        }
        Ok(())
    }
}

impl CapabilityProbeLease {
    pub(crate) fn from_complete_descendant_containment_probe(
        probe_id: impl Into<String>,
        facts: CompleteDescendantContainmentFacts,
    ) -> Result<Self, String> {
        Self::from_complete_descendant_containment_probe_with_observer(
            probe_id,
            facts,
            Rc::new(ProcessContainment::host_guarantee),
        )
    }

    fn from_complete_descendant_containment_probe_with_observer(
        probe_id: impl Into<String>,
        facts: CompleteDescendantContainmentFacts,
        observe_host: Rc<dyn Fn() -> Option<ProcessContainmentGuarantee>>,
    ) -> Result<Self, String> {
        let owner = CompleteDescendantContainmentOwner {
            facts: facts.clone(),
            observe_host,
        };
        let lease = Self::from_typed_probe(
            ScenarioCapability::CompleteDescendantContainment,
            probe_id,
            CapabilityProbeFacts::CompleteDescendantContainment(facts),
            CapabilityLeaseOwner::CompleteDescendantContainment(Rc::new(owner)),
        )?;
        lease.validate_complete_descendant_containment()?;
        Ok(lease)
    }

    pub(crate) fn validate_complete_descendant_containment(&self) -> Result<(), String> {
        self.validate_access(ScenarioCapability::CompleteDescendantContainment)?;
        let (
            CapabilityProbeFacts::CompleteDescendantContainment(facts),
            CapabilityLeaseOwner::CompleteDescendantContainment(owner),
        ) = (&self.facts, &self.owner)
        else {
            return Err(self.wrong_owner_error(ScenarioCapability::CompleteDescendantContainment));
        };
        owner.validate(facts)
    }

    #[cfg(test)]
    pub(crate) fn complete_descendant_containment_for_test(
        probe_id: impl Into<String>,
        observe_host: impl Fn() -> Option<ProcessContainmentGuarantee> + 'static,
    ) -> Self {
        let observed = observe_host().expect("test containment host must report a guarantee");
        let backend = match observed {
            ProcessContainmentGuarantee::CompleteDescendantTree => {
                ProcessContainmentBackend::WindowsJobObject
            }
            ProcessContainmentGuarantee::ProcessGroupOnly => {
                ProcessContainmentBackend::UnixProcessGroup
            }
        };
        let facts = CompleteDescendantContainmentFacts::new(
            observed,
            Some(observed),
            backend,
            COMPLETE_DESCENDANT_CONTAINMENT_OWNER_ID,
        )
        .expect("test containment facts must be valid");
        Self::from_complete_descendant_containment_probe_with_observer(
            probe_id,
            facts,
            Rc::new(observe_host),
        )
        .expect("test containment lease must be valid")
    }
}

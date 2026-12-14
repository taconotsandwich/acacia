use std::fmt;

use super::CapabilityProbeLease;

impl fmt::Debug for CapabilityProbeLease {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CapabilityProbeLease")
            .field("capability", &self.capability)
            .field("probe_id", &self.probe_id)
            .field("facts", &self.facts)
            .field("lease_owners", &self.owner.strong_count())
            .finish()
    }
}

impl PartialEq for CapabilityProbeLease {
    fn eq(&self, other: &Self) -> bool {
        self.capability == other.capability
            && self.probe_id == other.probe_id
            && self.facts == other.facts
            && self.owner.ptr_eq(&other.owner)
    }
}

impl Eq for CapabilityProbeLease {}

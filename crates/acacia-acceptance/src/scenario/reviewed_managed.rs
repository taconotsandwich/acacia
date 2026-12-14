#[cfg(test)]
#[path = "../tests/scenario/reviewed_managed/abi.rs"]
mod abi;
mod artifact;
mod protocol;

#[cfg(test)]
pub(in crate::scenario) use abi::{
    ManagedAbiObservation, ManagedAbiViolation, observe_managed_abi, qualify_managed_abi,
};
#[cfg(test)]
pub(in crate::scenario) use artifact::{
    FieldIdentityArtifact, ManagedExternalFileArtifact, ManagedNegativeControlArtifact, ManagedProducerArtifact,
    ManagedProducerFileArtifact, ManagedTeardownArtifact, ManagedWorkerArtifact, ManagedWorkerResult,
};
pub(in crate::scenario) use artifact::{ManagedClockArtifact, ManagedWorkerCase};
#[cfg(test)]
pub(in crate::scenario) use protocol::{
    EVIDENCE_FILE, MANAGED_CLOCK_ENV, PRODUCER_FILES, WORKER_RESULT_ENV, WORKER_ROOT_ENV, publish_worker_result,
    worker_clr_environment, worker_paths,
};
pub(in crate::scenario) use protocol::{RESULT_FILE, read_strict_result};

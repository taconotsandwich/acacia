mod artifact;
mod protocol;

#[cfg(test)]
pub(in crate::scenario) use artifact::{
    FieldIdentityArtifact, ManagedExternalFileArtifact, ManagedNegativeControlArtifact,
    ManagedProducerArtifact, ManagedProducerFileArtifact, ManagedTeardownArtifact,
    ManagedWorkerResult,
};
pub(in crate::scenario) use artifact::{
    ManagedClockArtifact, ManagedWorkerArtifact, ManagedWorkerCase,
};
#[cfg(test)]
pub(in crate::scenario) use protocol::{publish_worker_result, worker_paths, PRODUCER_FILES};
pub(in crate::scenario) use protocol::{
    read_strict_result, MANAGED_CLOCK_ENV, RESULT_FILE, WORKER_RESULT_ENV, WORKER_ROOT_ENV,
};

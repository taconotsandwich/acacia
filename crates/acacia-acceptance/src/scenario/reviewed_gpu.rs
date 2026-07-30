#![allow(
    dead_code,
    reason = "GPU worker projections are consumed by the reviewed binding landed after ownership"
)]

mod artifact;
#[cfg(test)]
mod device;
mod protocol;

pub(in crate::scenario) use artifact::{GpuIdentityArtifact, GpuWorkerArtifact, GpuWorkerCase};
#[cfg(test)]
pub(in crate::scenario) use artifact::{GpuTeardownArtifact, GpuWorkerResult};
#[cfg(test)]
pub(in crate::scenario) use device::{run_with_gpu_lease, GpuReadbackSession};
#[cfg(test)]
pub(in crate::scenario) use protocol::{publish_worker_result, worker_paths};
pub(in crate::scenario) use protocol::{
    read_strict_result, GPU_CAPABILITY_ENV_VALUE, RESULT_FILE, WORKER_CASE_ENV, WORKER_RESULT_ENV,
};

mod artifact;
#[cfg(test)]
#[path = "../tests/scenario/reviewed_gpu/device/mod.rs"]
mod device;
mod protocol;

pub(in crate::scenario) use artifact::{GpuIdentityArtifact, GpuWorkerArtifact, GpuWorkerCase};
#[cfg(test)]
pub(in crate::scenario) use artifact::{GpuTeardownArtifact, GpuWorkerResult};
#[cfg(test)]
pub(in crate::scenario) use device::{GpuReadbackSession, run_with_gpu_lease};
#[cfg(test)]
pub(in crate::scenario) use protocol::{
    GPU_CAPABILITY_ENV_VALUE, WORKER_CASE_ENV, WORKER_RESULT_ENV, publish_worker_result, worker_paths,
};
pub(in crate::scenario) use protocol::{RESULT_FILE, read_strict_result};

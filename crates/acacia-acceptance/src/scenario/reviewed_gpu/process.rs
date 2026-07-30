use std::time::Duration;

use super::{GpuWorkerArtifact, GpuWorkerCase};
use crate::scenario::ScenarioScope;

const WORKER_TIMEOUT: Duration = Duration::from_secs(60);

pub(super) fn execute(
    scope: &mut ScenarioScope,
    case: GpuWorkerCase,
) -> Result<GpuWorkerArtifact, String> {
    let mut invocation = scope.gpu_readback()?.worker_invocation(case)?;
    let process = scope
        .processes_mut()
        .spawn(
            format!("gpu-{}-worker", case.as_str()),
            &mut invocation.command,
        )
        .map_err(|error| format!("start exact GPU worker artifact: {error}"))?;
    let status = scope
        .processes_mut()
        .wait_for_exit(process, WORKER_TIMEOUT)
        .map_err(|error| format!("wait for exact GPU worker artifact: {error}"))?;
    scope.gpu_readback()?.complete_worker(&invocation, status)
}

use std::time::Duration;

use super::{ManagedWorkerArtifact, ManagedWorkerCase};
use crate::scenario::ScenarioScope;

const WORKER_TIMEOUT: Duration = Duration::from_secs(600);

pub(in crate::scenario) fn execute(
    scope: &mut ScenarioScope,
    case: ManagedWorkerCase,
) -> Result<ManagedWorkerArtifact, String> {
    let mut invocation = scope.managed_coreclr()?.worker_invocation(case)?;
    let process = scope
        .processes_mut()
        .spawn(
            format!("managed-{}-worker", case.as_str()),
            &mut invocation.command,
        )
        .map_err(|error| format!("start exact managed worker artifact: {error}"))?;
    let status = scope
        .processes_mut()
        .wait_for_exit(process, WORKER_TIMEOUT)
        .map_err(|error| format!("wait for exact managed worker artifact: {error}"))?;
    scope
        .managed_coreclr()?
        .complete_worker(&invocation, status)
}

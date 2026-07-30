use super::{
    ResourceCleanupFailure, ResourceCleanupObservation, ResourceCleanupReport, ScenarioScope,
};

const RESOURCE: &str = "capability:complete-descendant-containment";

impl ScenarioScope {
    pub(super) fn reap_processes_and_revalidate_containment(&mut self) -> ResourceCleanupReport {
        let mut cleanup = self.processes.reap_all();
        match self.plan.as_ref() {
            Some(plan) => {
                match plan
                    .capability_decision()
                    .revalidate_complete_descendant_containment()
                {
                    Ok(true) => cleanup.observations.push(ResourceCleanupObservation {
                        resource: RESOURCE.to_owned(),
                        detail: "retained containment lease and host guarantee revalidated after \
                                 process draining"
                            .to_owned(),
                    }),
                    Ok(false) => {}
                    Err(message) => cleanup.failures.push(ResourceCleanupFailure {
                        resource: RESOURCE.to_owned(),
                        message,
                    }),
                }
            }
            None => cleanup.failures.push(ResourceCleanupFailure {
                resource: RESOURCE.to_owned(),
                message: "containment cannot be revalidated without a scenario plan".to_owned(),
            }),
        }
        cleanup
    }
}

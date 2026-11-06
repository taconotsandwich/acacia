use std::{
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use acacia_process_supervisor::{
    ProcessContainment, ProcessContainmentGuarantee, ProcessSpawnError,
};

use super::{CapabilityProbeLease, CapabilityProbeRegistry};
use crate::contract::{
    COMPLETE_DESCENDANT_CONTAINMENT_OWNER_ID, CompleteDescendantContainmentFacts,
    ProcessContainmentBackend, ScenarioCapability,
};

const PROBE_ID: &str = "complete-descendant-containment";
const CONTROL_TIMEOUT: Duration = Duration::from_secs(5);
const CONTROL_POLL_INTERVAL: Duration = Duration::from_millis(10);

pub(super) fn register_complete_descendant_containment_probe(
    registry: &mut CapabilityProbeRegistry,
) -> Result<(), String> {
    match complete_descendant_containment_probe(
        ProcessContainment::host_guarantee(),
        host_backend(),
        RealContainmentControl::default,
    ) {
        ContainmentProbeResult::Available { facts } => {
            match CapabilityProbeLease::from_complete_descendant_containment_probe(PROBE_ID, facts)
            {
                Ok(lease) => registry.register_available(lease),
                Err(reason) => registry.register_failed(
                    ScenarioCapability::CompleteDescendantContainment,
                    PROBE_ID,
                    format!("claimed containment owner validation failed: {reason}"),
                ),
            }
        }
        ContainmentProbeResult::InsufficientGuarantee { facts } => {
            registry.register_insufficient_guarantee(PROBE_ID, facts)
        }
        ContainmentProbeResult::Failed { reason } => registry.register_failed(
            ScenarioCapability::CompleteDescendantContainment,
            PROBE_ID,
            reason,
        ),
    }
}

fn host_backend() -> ProcessContainmentBackend {
    #[cfg(windows)]
    {
        ProcessContainmentBackend::WindowsJobObject
    }
    #[cfg(unix)]
    {
        ProcessContainmentBackend::UnixProcessGroup
    }
    #[cfg(not(any(unix, windows)))]
    {
        ProcessContainmentBackend::Unsupported
    }
}

enum ContainmentProbeResult {
    Available {
        facts: CompleteDescendantContainmentFacts,
    },
    InsufficientGuarantee {
        facts: CompleteDescendantContainmentFacts,
    },
    Failed {
        reason: String,
    },
}

fn complete_descendant_containment_probe<Control: ContainmentControl>(
    observed: Option<ProcessContainmentGuarantee>,
    backend: ProcessContainmentBackend,
    control: impl FnOnce() -> Control,
) -> ContainmentProbeResult {
    let Some(expected) = observed else {
        let facts = match CompleteDescendantContainmentFacts::new(
            ProcessContainmentGuarantee::CompleteDescendantTree,
            None,
            backend,
            COMPLETE_DESCENDANT_CONTAINMENT_OWNER_ID,
        ) {
            Ok(facts) => facts,
            Err(reason) => {
                return ContainmentProbeResult::Failed {
                    reason: format!("containment observation is internally inconsistent: {reason}"),
                };
            }
        };
        return ContainmentProbeResult::InsufficientGuarantee { facts };
    };
    let facts = match CompleteDescendantContainmentFacts::new(
        expected,
        observed,
        backend,
        COMPLETE_DESCENDANT_CONTAINMENT_OWNER_ID,
    ) {
        Ok(facts) => facts,
        Err(reason) => {
            return ContainmentProbeResult::Failed {
                reason: format!("containment observation is internally inconsistent: {reason}"),
            };
        }
    };
    let mut control = control();
    macro_rules! require_stage {
        ($stage:literal, $result:expr_2021) => {
            if let Err(reason) = $result {
                return ContainmentProbeResult::Failed {
                    reason: format!("claimed containment {} failed: {reason}", $stage),
                };
            }
        };
    }
    require_stage!("owner-validation", control.validate_owner(&facts));
    require_stage!("attach", control.attach());
    require_stage!("terminate", control.terminate());
    require_stage!("reap", control.reap());
    require_stage!("drain", control.drain());
    require_stage!(
        "post-drain-owner-validation",
        control.validate_owner(&facts)
    );
    ContainmentProbeResult::Available { facts }
}

trait ContainmentControl {
    fn validate_owner(&mut self, facts: &CompleteDescendantContainmentFacts) -> Result<(), String>;
    fn attach(&mut self) -> Result<(), String>;
    fn terminate(&mut self) -> Result<(), String>;
    fn reap(&mut self) -> Result<(), String>;
    fn drain(&mut self) -> Result<(), String>;
}

#[derive(Default)]
struct RealContainmentControl {
    child: Option<Child>,
    containment: Option<ProcessContainment>,
}

impl RealContainmentControl {
    fn containment(&self) -> Result<&ProcessContainment, String> {
        self.containment
            .as_ref()
            .ok_or_else(|| "control process is not attached".to_owned())
    }

    fn child_mut(&mut self) -> Result<&mut Child, String> {
        self.child
            .as_mut()
            .ok_or_else(|| "control process is not attached".to_owned())
    }
}

impl ContainmentControl for RealContainmentControl {
    fn validate_owner(&mut self, facts: &CompleteDescendantContainmentFacts) -> Result<(), String> {
        if facts.owner_identity() != COMPLETE_DESCENDANT_CONTAINMENT_OWNER_ID {
            return Err("unexpected containment owner identity".to_owned());
        }
        let observed = ProcessContainment::host_guarantee();
        if observed != facts.observed() {
            return Err(format!(
                "host guarantee is {observed:?}, retained facts report {:?}",
                facts.observed()
            ));
        }
        Ok(())
    }

    fn attach(&mut self) -> Result<(), String> {
        if self.child.is_some() || self.containment.is_some() {
            return Err("control process was attached more than once".to_owned());
        }
        let executable = std::env::current_exe()
            .and_then(|path| path.canonicalize())
            .map_err(|error| format!("resolve control executable: {error}"))?;
        let mut command = Command::new(executable);
        command
            .arg("--help")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let (child, containment) = ProcessContainment::spawn(&mut command).map_err(spawn_error)?;
        self.child = Some(child);
        self.containment = Some(containment);
        Ok(())
    }

    fn terminate(&mut self) -> Result<(), String> {
        self.containment()?
            .terminate()
            .map_err(|error| format!("terminate control tree: {error}"))
    }

    fn reap(&mut self) -> Result<(), String> {
        let deadline = Instant::now() + CONTROL_TIMEOUT;
        loop {
            if self
                .child_mut()?
                .try_wait()
                .map_err(|error| format!("reap control root: {error}"))?
                .is_some()
            {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err("control root did not reap before the bounded deadline".to_owned());
            }
            thread::sleep(CONTROL_POLL_INTERVAL);
        }
    }

    fn drain(&mut self) -> Result<(), String> {
        let deadline = Instant::now() + CONTROL_TIMEOUT;
        loop {
            if self
                .containment()?
                .is_empty()
                .map_err(|error| format!("inspect control tree: {error}"))?
            {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err("control tree did not drain before the bounded deadline".to_owned());
            }
            thread::sleep(CONTROL_POLL_INTERVAL);
        }
    }
}

impl Drop for RealContainmentControl {
    fn drop(&mut self) {
        if let Some(containment) = &self.containment {
            let _ = containment.terminate();
        }
        if let Some(child) = &mut self.child {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn spawn_error(error: ProcessSpawnError) -> String {
    format!("{}; cleanup-complete={}", error, error.cleanup_complete())
}

#[cfg(test)]
#[path = "../../../tests/contract/execution/probes/containment/mod.rs"]
mod tests;

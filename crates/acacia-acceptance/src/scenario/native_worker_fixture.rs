use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    process::Command,
    rc::Rc,
};

use super::{ScenarioAdapterResources, ScenarioScope, prepare_command_environment, set_controlled_command_path};
use crate::{
    CapabilityExecutionDecision, CapabilityProbeLease, ScenarioAdapter, ScenarioCapability,
    executable_artifact::CurrentExecutableIdentity,
};

const RESOURCE_NAME: &str = "native-worker-fixture";

struct NativeWorkerFixtureState {
    retained_worker: CurrentExecutableIdentity,
    containment: CapabilityProbeLease,
    closed: bool,
}

impl NativeWorkerFixtureState {
    fn validate(&self) -> Result<(), String> {
        self.containment
            .validate_complete_descendant_containment()
            .map_err(|error| format!("validate retained process-containment lease: {error}"))?;
        self.retained_worker
            .validate_unchanged()
            .map_err(|error| format!("validate retained native worker executable: {error}"))?;
        Ok(())
    }

    fn close(&mut self) -> Result<(), String> {
        if self.closed {
            return Err("scenario native worker fixture was already closed".to_owned());
        }
        self.validate()?;
        self.closed = true;
        Ok(())
    }
}

pub(crate) struct NativeWorkerFixture {
    state: Rc<RefCell<NativeWorkerFixtureState>>,
    filesystem_root: PathBuf,
}

impl std::fmt::Debug for NativeWorkerFixture {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let open = self.state.try_borrow().is_ok_and(|state| !state.closed);
        formatter
            .debug_struct("NativeWorkerFixture")
            .field("filesystem_root", &self.filesystem_root)
            .field("open", &open)
            .finish()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct NativeWorkerFixtureIdentity {
    pub(crate) worker_path: PathBuf,
    pub(crate) worker_byte_length: u64,
    pub(crate) worker_identity: String,
}

impl NativeWorkerFixture {
    fn install(
        filesystem_root: &Path,
        scenario_root: &Path,
        decision: &CapabilityExecutionDecision,
        resources: &mut ScenarioAdapterResources,
    ) -> Result<Self, String> {
        let retained_worker = CurrentExecutableIdentity::current_exe()
            .map_err(|error| format!("capture current native worker executable: {error}"))?;
        Self::install_with_identity(filesystem_root, scenario_root, decision, retained_worker, resources)
    }

    #[cfg(test)]
    fn install_with_executable(
        filesystem_root: &Path,
        scenario_root: &Path,
        decision: &CapabilityExecutionDecision,
        executable: PathBuf,
        resources: &mut ScenarioAdapterResources,
    ) -> Result<Self, String> {
        let retained_worker = CurrentExecutableIdentity::capture(executable)
            .map_err(|error| format!("capture native worker executable: {error}"))?;
        Self::install_with_identity(filesystem_root, scenario_root, decision, retained_worker, resources)
    }

    fn install_with_identity(
        filesystem_root: &Path,
        scenario_root: &Path,
        decision: &CapabilityExecutionDecision,
        retained_worker: CurrentExecutableIdentity,
        resources: &mut ScenarioAdapterResources,
    ) -> Result<Self, String> {
        validate_owned_workspace(filesystem_root, scenario_root)?;
        let containment = containment_lease(decision)?;
        containment
            .validate_complete_descendant_containment()
            .map_err(|error| format!("validate process-containment lease: {error}"))?;

        let state = Rc::new(RefCell::new(NativeWorkerFixtureState {
            retained_worker,
            containment: containment.clone(),
            closed: false,
        }));
        let close_state = Rc::clone(&state);
        resources.register(RESOURCE_NAME, move || {
            let mut state = close_state
                .try_borrow_mut()
                .map_err(|_| "scenario native worker fixture is still borrowed during close".to_owned())?;
            state.close()
        })?;
        Ok(Self {
            state,
            filesystem_root: filesystem_root.to_owned(),
        })
    }

    pub(crate) fn command(&self) -> Result<Command, String> {
        let executable = {
            let state = self
                .state
                .try_borrow()
                .map_err(|_| "scenario native worker fixture is mutably borrowed".to_owned())?;
            if state.closed {
                return Err("scenario native worker fixture is closed".to_owned());
            }
            state.validate()?;
            state.retained_worker.canonical_path().to_owned()
        };
        let mut command = Command::new(executable);
        prepare_command_environment(&mut command, &self.filesystem_root)?;
        set_controlled_command_path(&mut command, &[])?;
        Ok(command)
    }

    pub(crate) fn identity(&self) -> Result<NativeWorkerFixtureIdentity, String> {
        let state = self
            .state
            .try_borrow()
            .map_err(|_| "scenario native worker fixture is mutably borrowed".to_owned())?;
        if state.closed {
            return Err("scenario native worker fixture is closed".to_owned());
        }
        state.validate()?;
        Ok(NativeWorkerFixtureIdentity {
            worker_path: state.retained_worker.canonical_path().to_owned(),
            worker_byte_length: state.retained_worker.byte_length(),
            worker_identity: state.retained_worker.identity_token(),
        })
    }
}

impl ScenarioScope {
    pub(crate) fn install_native_worker_fixture(&mut self) -> Result<(), String> {
        if self.native_worker_fixture.is_some() {
            return Err("native worker fixture was installed more than once".to_owned());
        }
        let (declares_runtime_play, declares_containment, decision) = {
            let plan = self
                .plan
                .as_ref()
                .ok_or_else(|| "native worker fixture installation requires a scenario plan".to_owned())?;
            (
                plan.metadata().adapters.contains(&ScenarioAdapter::RuntimePlay),
                plan.metadata()
                    .capabilities
                    .contains(&ScenarioCapability::CompleteDescendantContainment),
                plan.capability_decision().clone(),
            )
        };
        if !declares_runtime_play || !declares_containment {
            return Err(
                "native worker fixture requires reviewed runtime-play and complete-descendant-containment declarations"
                    .to_owned(),
            );
        }
        let Some((filesystem_root, scenario_root)) = self.workspace_paths() else {
            return Err("native worker fixture requires an installed scenario workspace".to_owned());
        };
        let filesystem_root = filesystem_root.to_owned();
        let scenario_root = scenario_root.to_owned();
        let fixture =
            NativeWorkerFixture::install(&filesystem_root, &scenario_root, &decision, &mut self.cleanup_resources)
                .map_err(|error| format!("install native worker fixture: {error}"))?;
        self.native_worker_fixture = Some(fixture);
        Ok(())
    }

    pub(crate) fn native_worker_fixture(&self) -> Result<&NativeWorkerFixture, String> {
        self.native_worker_fixture
            .as_ref()
            .ok_or_else(|| "native worker fixture is not installed".to_owned())
    }
}

fn containment_lease(decision: &CapabilityExecutionDecision) -> Result<&CapabilityProbeLease, String> {
    if !decision.qualifies_execution() {
        return Err(format!(
            "native worker fixture requires an available capability decision, observed {:?}",
            decision.status()
        ));
    }
    let mut leases = decision.available_leases();
    let lease = leases
        .next()
        .ok_or_else(|| "native worker fixture requires a containment lease".to_owned())?;
    if lease.capability() != ScenarioCapability::CompleteDescendantContainment || leases.next().is_some() {
        return Err("native worker fixture requires exactly one complete-descendant-containment lease".to_owned());
    }
    Ok(lease)
}

fn validate_owned_workspace(filesystem_root: &Path, scenario_root: &Path) -> Result<(), String> {
    if !filesystem_root.is_dir() {
        return Err(format!(
            "native worker filesystem root {} is not an installed scenario directory",
            filesystem_root.display()
        ));
    }
    if !scenario_root.is_dir() || !filesystem_root.starts_with(scenario_root) {
        return Err(format!(
            "native worker scenario root {} does not own workspace root {}",
            scenario_root.display(),
            filesystem_root.display()
        ));
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/scenario/native_worker_fixture/mod.rs"]
mod tests;

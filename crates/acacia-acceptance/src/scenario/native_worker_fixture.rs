use std::{
    cell::RefCell,
    fs,
    path::{Path, PathBuf},
    process::Command,
    rc::Rc,
};

use acacia_asset::Sha256Digest;

use super::{
    ScenarioAdapterResources, ScenarioScope, prepare_command_environment,
    set_controlled_command_path,
};
use crate::{
    CapabilityExecutionDecision, CapabilityProbeLease, ScenarioAdapter, ScenarioCapability,
    executable_artifact::{ExecutableRole, HostedExecutableArtifact, RequiredExecutableArtifact},
};

const RESOURCE_NAME: &str = "native-worker-fixture";
const FIXTURE_ROOT_NAME: &str = "native-worker-fixture";

struct NativeWorkerFixtureState {
    retained_worker: RequiredExecutableArtifact,
    hosted_worker: HostedExecutableArtifact,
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
            .map_err(|error| format!("validate retained acceptance test executable: {error}"))?;
        self.hosted_worker
            .validate_unchanged(&self.retained_worker)
            .map_err(|error| format!("validate hosted acceptance test executable: {error}"))?;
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
    pub(crate) worker_source_path: PathBuf,
    pub(crate) worker_hosted_path: PathBuf,
    pub(crate) worker_byte_length: u64,
    pub(crate) worker_sha256: Sha256Digest,
}

impl NativeWorkerFixture {
    fn install(
        filesystem_root: &Path,
        scenario_root: &Path,
        decision: &CapabilityExecutionDecision,
        resources: &mut ScenarioAdapterResources,
    ) -> Result<Self, String> {
        validate_owned_workspace(filesystem_root, scenario_root)?;
        let containment = containment_lease(decision)?;
        containment
            .validate_complete_descendant_containment()
            .map_err(|error| format!("validate process-containment lease: {error}"))?;

        let retained_worker =
            RequiredExecutableArtifact::from_environment(ExecutableRole::AcceptanceTest)
                .map_err(|error| format!("capture exact acceptance test executable: {error}"))?;

        let fixture_root = create_owned_directory(scenario_root, FIXTURE_ROOT_NAME)?;
        let bin_root = create_owned_directory(&fixture_root, "bin")?;

        let hosted_worker = retained_worker
            .copy_into(&bin_root)
            .map_err(|error| format!("host exact acceptance test executable: {error}"))?;
        let state = Rc::new(RefCell::new(NativeWorkerFixtureState {
            retained_worker,
            hosted_worker,
            containment: containment.clone(),
            closed: false,
        }));
        let close_state = Rc::clone(&state);
        resources.register(RESOURCE_NAME, move || {
            let mut state = close_state.try_borrow_mut().map_err(|_| {
                "scenario native worker fixture is still borrowed during close".to_owned()
            })?;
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
            state.hosted_worker.canonical_path().to_owned()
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
            worker_source_path: state.retained_worker.canonical_path().to_owned(),
            worker_hosted_path: state.hosted_worker.canonical_path().to_owned(),
            worker_byte_length: state.retained_worker.byte_length(),
            worker_sha256: state.retained_worker.sha256().clone(),
        })
    }
}

impl ScenarioScope {
    pub(crate) fn install_native_worker_fixture(&mut self) -> Result<(), String> {
        if self.native_worker_fixture.is_some() {
            return Err("native worker fixture was installed more than once".to_owned());
        }
        let (declares_runtime_play, declares_containment, decision) = {
            let plan = self.plan.as_ref().ok_or_else(|| {
                "native worker fixture installation requires a scenario plan".to_owned()
            })?;
            (
                plan.metadata()
                    .adapters
                    .contains(&ScenarioAdapter::RuntimePlay),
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
            return Err(
                "native worker fixture requires an installed scenario workspace".to_owned(),
            );
        };
        let filesystem_root = filesystem_root.to_owned();
        let scenario_root = scenario_root.to_owned();
        let fixture = NativeWorkerFixture::install(
            &filesystem_root,
            &scenario_root,
            &decision,
            &mut self.cleanup_resources,
        )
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

fn containment_lease(
    decision: &CapabilityExecutionDecision,
) -> Result<&CapabilityProbeLease, String> {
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
    if lease.capability() != ScenarioCapability::CompleteDescendantContainment
        || leases.next().is_some()
    {
        return Err(
            "native worker fixture requires exactly one complete-descendant-containment lease"
                .to_owned(),
        );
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

fn create_owned_directory(parent: &Path, name: &str) -> Result<PathBuf, String> {
    let path = parent.join(name);
    fs::create_dir(&path).map_err(|error| {
        format!(
            "create native worker fixture directory {}: {error}",
            path.display()
        )
    })?;
    let canonical = path.canonicalize().map_err(|error| {
        format!(
            "canonicalize native worker fixture directory {}: {error}",
            path.display()
        )
    })?;
    if canonical != path {
        return Err(format!(
            "native worker fixture directory {} resolved to {}",
            path.display(),
            canonical.display()
        ));
    }
    Ok(canonical)
}

#[cfg(test)]
#[path = "../tests/scenario/native_worker_fixture/mod.rs"]
mod tests;

use std::{
    cell::RefCell,
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
    rc::Rc,
};

use super::{
    InstalledAdapterReport, InstalledClockControl, InstalledRandomnessControl,
    ScenarioAdapterResources, prepare_command_environment, set_controlled_command_path,
};
use crate::{
    CapabilityExecutionDecision, CapabilityProbeLease, ClockControl, GPU_CAPABILITY_ENV,
    RandomnessControl, ScenarioAdapter, ScenarioCapability,
    bounded_file::read_bounded_nofollow_regular_file,
    executable_artifact::{ExecutableRole, HostedExecutableArtifact, RequiredExecutableArtifact},
    scenario::{
        ScenarioScope,
        reviewed_gpu::{
            GPU_CAPABILITY_ENV_VALUE, GpuIdentityArtifact, GpuWorkerArtifact, GpuWorkerCase,
            RESULT_FILE, WORKER_CASE_ENV, WORKER_RESULT_ENV, read_strict_result,
        },
    },
};

const RESOURCE_NAME: &str = "gpu-readback";
const OUTPUT_LIMIT: u64 = 1024 * 1024;

struct GpuReadbackState {
    retained_worker: RequiredExecutableArtifact,
    hosted_worker: HostedExecutableArtifact,
    gpu: CapabilityProbeLease,
    containment: CapabilityProbeLease,
    expected_identity: GpuIdentityArtifact,
    filesystem_root: PathBuf,
    result_path: PathBuf,
    completed_case: Option<GpuWorkerCase>,
    closed: bool,
}

impl GpuReadbackState {
    fn validate(&self) -> Result<(), String> {
        let observed_identity = GpuIdentityArtifact::from_lease(&self.gpu)?;
        if observed_identity != self.expected_identity {
            return Err(format!(
                "retained GPU identity changed from {:?} to {observed_identity:?}",
                self.expected_identity
            ));
        }
        self.containment
            .validate_complete_descendant_containment()
            .map_err(|error| format!("validate retained process-containment lease: {error}"))?;
        self.retained_worker
            .validate_unchanged()
            .map_err(|error| format!("validate retained acceptance-test worker: {error}"))?;
        self.hosted_worker
            .validate_unchanged(&self.retained_worker)
            .map_err(|error| format!("validate hosted acceptance-test worker: {error}"))?;
        if let Some(case) = self.completed_case {
            let artifact = read_strict_result(&self.result_path, &self.filesystem_root, case)?;
            artifact.validate_parent_lease(&self.gpu)?;
        }
        Ok(())
    }

    fn close(&mut self) -> Result<(), String> {
        if self.closed {
            return Err("scenario gpu-readback adapter was already closed".to_owned());
        }
        self.validate()?;
        self.closed = true;
        Ok(())
    }
}

pub struct GpuReadbackAdapter {
    state: Rc<RefCell<GpuReadbackState>>,
    filesystem_root: PathBuf,
}

impl std::fmt::Debug for GpuReadbackAdapter {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (open, worker, completed_case) =
            self.state
                .try_borrow()
                .map_or((false, None, None), |state| {
                    (
                        !state.closed,
                        Some(state.hosted_worker.canonical_path().to_owned()),
                        state.completed_case,
                    )
                });
        formatter
            .debug_struct("GpuReadbackAdapter")
            .field("filesystem_root", &self.filesystem_root)
            .field("open", &open)
            .field("worker", &worker)
            .field("completed_case", &completed_case)
            .finish()
    }
}

pub(in crate::scenario) struct GpuWorkerInvocation {
    pub(in crate::scenario) case: GpuWorkerCase,
    pub(in crate::scenario) command: Command,
    pub(in crate::scenario) result_path: PathBuf,
    pub(in crate::scenario) stdout_path: PathBuf,
    pub(in crate::scenario) stderr_path: PathBuf,
}

impl GpuReadbackAdapter {
    pub(in crate::scenario) fn install(
        clock: ClockControl,
        randomness: RandomnessControl,
        filesystem_root: &Path,
        scenario_root: &Path,
        decision: &CapabilityExecutionDecision,
        resources: &mut ScenarioAdapterResources,
    ) -> Result<Self, String> {
        validate_workspace(filesystem_root, scenario_root)?;
        if clock != ClockControl::None {
            return Err("gpu-readback has no clock consumer or readback".to_owned());
        }
        if randomness != RandomnessControl::None {
            return Err("gpu-readback has no random-seed consumer or readback".to_owned());
        }
        let (gpu, containment) = exact_leases(decision)?;
        let expected_identity = GpuIdentityArtifact::from_lease(gpu)?;
        containment
            .validate_complete_descendant_containment()
            .map_err(|error| format!("validate process-containment lease: {error}"))?;
        let retained_worker = resources
            .executables()
            .capture(ExecutableRole::AcceptanceTest)
            .map_err(|error| format!("capture exact acceptance-test worker: {error}"))?;
        let hosted_worker = retained_worker
            .copy_into(scenario_root)
            .map_err(|error| format!("host exact acceptance-test worker: {error}"))?;
        let state = Rc::new(RefCell::new(GpuReadbackState {
            retained_worker,
            hosted_worker,
            gpu: gpu.clone(),
            containment: containment.clone(),
            expected_identity,
            filesystem_root: filesystem_root.to_owned(),
            result_path: filesystem_root.join(RESULT_FILE),
            completed_case: None,
            closed: false,
        }));
        let close_state = Rc::clone(&state);
        resources.register(RESOURCE_NAME, move || {
            let mut state = close_state.try_borrow_mut().map_err(|_| {
                "scenario gpu-readback state is still borrowed during close".to_owned()
            })?;
            state.close()
        })?;
        Ok(Self {
            state,
            filesystem_root: filesystem_root.to_owned(),
        })
    }

    #[must_use]
    pub fn installation(&self) -> InstalledAdapterReport {
        InstalledAdapterReport::observed(
            ScenarioAdapter::GpuReadback,
            self.filesystem_root.clone(),
            InstalledAdapterReport::SHARED_SCENARIO_WORKSPACE,
            InstalledClockControl::None,
            InstalledRandomnessControl::None,
        )
    }

    pub(in crate::scenario) fn worker_invocation(
        &self,
        case: GpuWorkerCase,
    ) -> Result<GpuWorkerInvocation, String> {
        let (worker, result_path) = {
            let state = self
                .state
                .try_borrow()
                .map_err(|_| "scenario gpu-readback state is mutably borrowed".to_owned())?;
            if state.closed {
                return Err("scenario gpu-readback adapter is closed".to_owned());
            }
            if state.completed_case.is_some() {
                return Err("scenario gpu-readback worker already completed".to_owned());
            }
            state.validate()?;
            (
                state.hosted_worker.canonical_path().to_owned(),
                state.result_path.clone(),
            )
        };
        if result_path.exists() {
            return Err(format!(
                "GPU worker result already exists at {}",
                result_path.display()
            ));
        }
        let scenario_root = self
            .filesystem_root
            .parent()
            .ok_or_else(|| "gpu-readback filesystem root has no scenario parent".to_owned())?;
        let stdout_path = scenario_root.join(format!("gpu-{}.stdout", case.as_str()));
        let stderr_path = scenario_root.join(format!("gpu-{}.stderr", case.as_str()));
        let stdout = create_capture(&stdout_path, "stdout")?;
        let stderr = create_capture(&stderr_path, "stderr")?;
        let mut command = Command::new(worker);
        command.args([
            "--exact",
            case.helper_name(),
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ]);
        prepare_command_environment(&mut command, &self.filesystem_root)?;
        // The worker must load the Vulkan driver used by the retained parent lease.
        for name in ["LD_LIBRARY_PATH", "VK_DRIVER_FILES"] {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        set_controlled_command_path(&mut command, &[])?;
        command
            .env(GPU_CAPABILITY_ENV, GPU_CAPABILITY_ENV_VALUE)
            .env(WORKER_CASE_ENV, case.as_str())
            .env(WORKER_RESULT_ENV, &result_path)
            .stdin(Stdio::null())
            .stdout(Stdio::from(stdout))
            .stderr(Stdio::from(stderr));
        Ok(GpuWorkerInvocation {
            case,
            command,
            result_path,
            stdout_path,
            stderr_path,
        })
    }

    pub(in crate::scenario) fn complete_worker(
        &self,
        invocation: &GpuWorkerInvocation,
        status: ExitStatus,
    ) -> Result<GpuWorkerArtifact, String> {
        let stderr = read_output(&invocation.stderr_path, "GPU worker stderr")?;
        let stdout = read_output(&invocation.stdout_path, "GPU worker stdout")?;
        if !status.success() {
            return Err(format!(
                "GPU {} worker failed with {status}\nstdout:\n{}\nstderr:\n{}",
                invocation.case.as_str(),
                String::from_utf8_lossy(&stdout),
                String::from_utf8_lossy(&stderr)
            ));
        }
        let mut state = self
            .state
            .try_borrow_mut()
            .map_err(|_| "scenario gpu-readback state is already borrowed".to_owned())?;
        if state.closed {
            return Err("scenario gpu-readback adapter is closed".to_owned());
        }
        if state.completed_case.is_some() {
            return Err("scenario gpu-readback worker completed more than once".to_owned());
        }
        if invocation.result_path != state.result_path {
            return Err("GPU worker invocation result path changed".to_owned());
        }
        state.validate()?;
        let artifact = read_strict_result(
            &invocation.result_path,
            &state.filesystem_root,
            invocation.case,
        )?;
        artifact.validate_parent_lease(&state.gpu)?;
        state.completed_case = Some(invocation.case);
        Ok(artifact)
    }
}

fn create_capture(path: &Path, stream: &str) -> Result<File, String> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;

        options.custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW);
    }
    options
        .open(path)
        .map_err(|error| format!("create GPU worker {stream} capture: {error}"))
}

fn read_output(path: &Path, label: &str) -> Result<Vec<u8>, String> {
    read_bounded_nofollow_regular_file(path, label, OUTPUT_LIMIT, None)
        .map_err(|error| error.to_string())
}

fn validate_workspace(filesystem_root: &Path, scenario_root: &Path) -> Result<(), String> {
    if !filesystem_root.is_dir() {
        return Err(format!(
            "gpu-readback filesystem root {} is not an installed scenario directory",
            filesystem_root.display()
        ));
    }
    if !scenario_root.is_dir() || !filesystem_root.starts_with(scenario_root) {
        return Err(format!(
            "gpu-readback scenario root {} does not own workspace root {}",
            scenario_root.display(),
            filesystem_root.display()
        ));
    }
    Ok(())
}

fn exact_leases(
    decision: &CapabilityExecutionDecision,
) -> Result<(&CapabilityProbeLease, &CapabilityProbeLease), String> {
    if !decision.qualifies_execution() {
        return Err(format!(
            "gpu-readback requires an available capability decision, observed {:?}",
            decision.status()
        ));
    }
    let mut gpu = None;
    let mut containment = None;
    let mut unexpected = Vec::new();
    for lease in decision.available_leases() {
        match lease.capability() {
            ScenarioCapability::Gpu if gpu.replace(lease).is_none() => {}
            ScenarioCapability::CompleteDescendantContainment
                if containment.replace(lease).is_none() => {}
            capability => unexpected.push(capability.as_str()),
        }
    }
    match (gpu, containment, unexpected.is_empty()) {
        (Some(gpu), Some(containment), true) => Ok((gpu, containment)),
        _ => Err(format!(
            "gpu-readback requires exactly one GPU and one complete-descendant-containment \
             lease; unexpected or duplicate leases: {unexpected:?}"
        )),
    }
}

impl ScenarioScope {
    pub fn install_gpu_readback(&mut self) -> Result<(), String> {
        let (declared, clock, randomness, decision) = {
            let plan = self
                .plan
                .as_ref()
                .ok_or_else(|| "gpu-readback installation requires a scenario plan".to_owned())?;
            (
                plan.metadata().adapters.clone(),
                plan.metadata().clock,
                plan.metadata().randomness,
                plan.capability_decision().clone(),
            )
        };
        if !declared.contains(&ScenarioAdapter::GpuReadback) {
            return Err(self.installed_adapters.reject(
                "adapter `gpu-readback` was installed but is not declared by the reviewed scenario",
            ));
        }
        if self.gpu_readback.is_some() {
            return Err(self
                .installed_adapters
                .reject("adapter `gpu-readback` was installed more than once"));
        }
        let Some((filesystem_root, scenario_root)) = self.workspace_paths() else {
            return Err(self
                .installed_adapters
                .reject("gpu-readback installation requires an installed scenario workspace"));
        };
        let filesystem_root = filesystem_root.to_owned();
        let scenario_root = scenario_root.to_owned();
        let adapter = match GpuReadbackAdapter::install(
            clock,
            randomness,
            &filesystem_root,
            &scenario_root,
            &decision,
            &mut self.cleanup_resources,
        ) {
            Ok(adapter) => adapter,
            Err(error) => {
                let error = format!("install adapter `gpu-readback`: {error}");
                self.installed_adapters.reject(error.clone());
                return Err(error);
            }
        };
        self.installed_adapters
            .record(&declared, ScenarioAdapter::GpuReadback)?;
        self.gpu_readback = Some(adapter);
        Ok(())
    }

    pub fn gpu_readback(&self) -> Result<&GpuReadbackAdapter, String> {
        self.gpu_readback
            .as_ref()
            .ok_or_else(|| "gpu-readback adapter is not installed".to_owned())
    }
}

#[cfg(test)]
#[path = "../../tests/scenario/adapters/gpu_readback/mod.rs"]
mod tests;

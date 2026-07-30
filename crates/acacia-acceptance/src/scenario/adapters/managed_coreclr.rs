use std::{
    cell::RefCell,
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
    rc::Rc,
};

use super::{
    fixed_timestep_seconds, prepare_command_environment, set_controlled_command_path,
    InstalledAdapterReport, InstalledClockControl, InstalledRandomnessControl,
    ScenarioAdapterResources,
};
use crate::{
    bounded_file::read_bounded_nofollow_regular_file,
    executable_artifact::{ExecutableRole, HostedExecutableArtifact, RequiredExecutableArtifact},
    scenario::{
        reviewed_managed::{
            read_strict_result, ManagedClockArtifact, ManagedWorkerArtifact, ManagedWorkerCase,
            MANAGED_CLOCK_ENV, RESULT_FILE, WORKER_RESULT_ENV, WORKER_ROOT_ENV,
        },
        ScenarioScope,
    },
    CapabilityExecutionDecision, CapabilityProbeFacts, CapabilityProbeLease, ClockControl,
    RandomnessControl, ScenarioAdapter, ScenarioCapability,
};

const RESOURCE_NAME: &str = "managed-coreclr";
#[allow(
    dead_code,
    reason = "consumed by the managed Gherkin binding landed after adapter ownership"
)]
const OUTPUT_LIMIT: u64 = 1024 * 1024;

struct ManagedCoreclrState {
    retained_worker: RequiredExecutableArtifact,
    hosted_worker: HostedExecutableArtifact,
    dotnet_muxer: RequiredExecutableArtifact,
    dotnet_root: PathBuf,
    native_ffi: CapabilityProbeLease,
    dotnet: CapabilityProbeLease,
    containment: CapabilityProbeLease,
    filesystem_root: PathBuf,
    result_path: PathBuf,
    clock: ManagedClockArtifact,
    completed_case: Option<ManagedWorkerCase>,
    closed: bool,
}

impl ManagedCoreclrState {
    fn validate(&self) -> Result<(), String> {
        self.native_ffi
            .native_ffi_marker()
            .map_err(|error| format!("validate retained native-FFI lease: {error}"))?;
        self.dotnet
            .hostfxr()
            .map_err(|error| format!("validate retained .NET lease: {error}"))?;
        self.containment
            .validate_complete_descendant_containment()
            .map_err(|error| format!("validate retained process-containment lease: {error}"))?;
        self.retained_worker
            .validate_unchanged()
            .map_err(|error| format!("validate retained acceptance-test worker: {error}"))?;
        self.hosted_worker
            .validate_unchanged(&self.retained_worker)
            .map_err(|error| format!("validate hosted acceptance-test worker: {error}"))?;
        self.dotnet_muxer
            .validate_unchanged()
            .map_err(|error| format!("validate retained dotnet muxer: {error}"))?;
        validate_dotnet_root(&self.dotnet, &self.dotnet_root)?;
        if let Some(case) = self.completed_case {
            read_strict_result(&self.result_path, &self.filesystem_root, case, self.clock)?;
        }
        Ok(())
    }

    fn close(&mut self) -> Result<(), String> {
        if self.closed {
            return Err("scenario managed-coreclr adapter was already closed".to_owned());
        }
        self.validate()?;
        self.closed = true;
        Ok(())
    }
}

pub struct ManagedCoreclrAdapter {
    state: Rc<RefCell<ManagedCoreclrState>>,
    filesystem_root: PathBuf,
}

impl std::fmt::Debug for ManagedCoreclrAdapter {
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
            .debug_struct("ManagedCoreclrAdapter")
            .field("filesystem_root", &self.filesystem_root)
            .field("open", &open)
            .field("worker", &worker)
            .field("completed_case", &completed_case)
            .finish()
    }
}

#[allow(
    dead_code,
    reason = "consumed by the managed Gherkin binding landed after adapter ownership"
)]
pub(in crate::scenario) struct ManagedWorkerInvocation {
    pub(in crate::scenario) case: ManagedWorkerCase,
    pub(in crate::scenario) command: Command,
    pub(in crate::scenario) result_path: PathBuf,
    pub(in crate::scenario) stdout_path: PathBuf,
    pub(in crate::scenario) stderr_path: PathBuf,
}

impl ManagedCoreclrAdapter {
    pub(in crate::scenario) fn install(
        clock: ClockControl,
        randomness: RandomnessControl,
        filesystem_root: &Path,
        scenario_root: &Path,
        decision: &CapabilityExecutionDecision,
        resources: &mut ScenarioAdapterResources,
    ) -> Result<Self, String> {
        validate_workspace(filesystem_root, scenario_root)?;
        let clock = installed_clock(clock)?;
        if randomness != RandomnessControl::None {
            return Err("managed-coreclr has no random-seed consumer or readback".to_owned());
        }
        let (native_ffi, dotnet, containment) = exact_leases(decision)?;
        native_ffi
            .native_ffi_marker()
            .map_err(|error| format!("validate native-FFI lease: {error}"))?;
        dotnet
            .hostfxr()
            .map_err(|error| format!("validate .NET lease: {error}"))?;
        containment
            .validate_complete_descendant_containment()
            .map_err(|error| format!("validate process-containment lease: {error}"))?;
        let dotnet_root = dotnet_root(dotnet)?;
        let dotnet_muxer = RequiredExecutableArtifact::capture(
            ExecutableRole::Dotnet,
            dotnet_root.join(ExecutableRole::Dotnet.file_name()),
        )
        .map_err(|error| format!("capture exact dotnet muxer: {error}"))?;
        let retained_worker =
            RequiredExecutableArtifact::from_environment(ExecutableRole::AcceptanceTest)
                .map_err(|error| format!("capture exact acceptance-test worker: {error}"))?;
        let hosted_worker = retained_worker
            .copy_into(scenario_root)
            .map_err(|error| format!("host exact acceptance-test worker: {error}"))?;
        let state = Rc::new(RefCell::new(ManagedCoreclrState {
            retained_worker,
            hosted_worker,
            dotnet_muxer,
            dotnet_root,
            native_ffi: native_ffi.clone(),
            dotnet: dotnet.clone(),
            containment: containment.clone(),
            filesystem_root: filesystem_root.to_owned(),
            result_path: filesystem_root.join(RESULT_FILE),
            clock,
            completed_case: None,
            closed: false,
        }));
        let close_state = Rc::clone(&state);
        resources.register(RESOURCE_NAME, move || {
            let mut state = close_state.try_borrow_mut().map_err(|_| {
                "scenario managed-coreclr state is still borrowed during close".to_owned()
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
        let clock =
            self.state
                .try_borrow()
                .map_or(InstalledClockControl::None, |state| match state.clock {
                    ManagedClockArtifact::None => InstalledClockControl::None,
                    ManagedClockArtifact::FixedSeconds { seconds_bits } => {
                        InstalledClockControl::FixedSeconds { seconds_bits }
                    }
                });
        InstalledAdapterReport::observed(
            ScenarioAdapter::ManagedCoreclr,
            self.filesystem_root.clone(),
            clock,
            InstalledRandomnessControl::None,
        )
    }

    #[allow(
        dead_code,
        reason = "consumed by the managed Gherkin binding landed after adapter ownership"
    )]
    pub(in crate::scenario) fn worker_invocation(
        &self,
        case: ManagedWorkerCase,
    ) -> Result<ManagedWorkerInvocation, String> {
        let (worker, dotnet_root, dotnet_muxer, result_path, clock) = {
            let state = self
                .state
                .try_borrow()
                .map_err(|_| "scenario managed-coreclr state is mutably borrowed".to_owned())?;
            if state.closed {
                return Err("scenario managed-coreclr adapter is closed".to_owned());
            }
            if state.completed_case.is_some() {
                return Err("scenario managed-coreclr worker already completed".to_owned());
            }
            if case.reviewed_clock() != state.clock {
                return Err(format!(
                    "managed worker case `{}` requires {:?}, not installed {:?}",
                    case.as_str(),
                    case.reviewed_clock(),
                    state.clock
                ));
            }
            state.validate()?;
            (
                state.hosted_worker.canonical_path().to_owned(),
                state.dotnet_root.clone(),
                state.dotnet_muxer.canonical_path().to_owned(),
                state.result_path.clone(),
                state.clock,
            )
        };
        if result_path.exists() {
            return Err(format!(
                "managed worker result already exists at {}",
                result_path.display()
            ));
        }
        let scenario_root = self
            .filesystem_root
            .parent()
            .ok_or_else(|| "managed-coreclr filesystem root has no scenario parent".to_owned())?;
        let stdout_path = scenario_root.join(format!("managed-{}.stdout", case.as_str()));
        let stderr_path = scenario_root.join(format!("managed-{}.stderr", case.as_str()));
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
        set_controlled_command_path(&mut command, std::slice::from_ref(&dotnet_root))?;
        command
            .env("DOTNET_ROOT", &dotnet_root)
            .env(ExecutableRole::Dotnet.environment_variable(), dotnet_muxer)
            .env(WORKER_ROOT_ENV, &self.filesystem_root)
            .env(WORKER_RESULT_ENV, &result_path)
            .env(MANAGED_CLOCK_ENV, clock.environment_value())
            .env("DOTNET_CLI_TELEMETRY_OPTOUT", "1")
            .env("DOTNET_NOLOGO", "1")
            .env("MSBUILDDISABLENODEREUSE", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::from(stdout))
            .stderr(Stdio::from(stderr));
        Ok(ManagedWorkerInvocation {
            case,
            command,
            result_path,
            stdout_path,
            stderr_path,
        })
    }

    #[allow(
        dead_code,
        reason = "consumed by the managed Gherkin binding landed after adapter ownership"
    )]
    pub(in crate::scenario) fn complete_worker(
        &self,
        invocation: &ManagedWorkerInvocation,
        status: ExitStatus,
    ) -> Result<ManagedWorkerArtifact, String> {
        let stderr = read_output(&invocation.stderr_path, "managed worker stderr")?;
        let stdout = read_output(&invocation.stdout_path, "managed worker stdout")?;
        if !status.success() {
            return Err(format!(
                "managed {} worker failed with {status}\nstdout:\n{}\nstderr:\n{}",
                invocation.case.as_str(),
                String::from_utf8_lossy(&stdout),
                String::from_utf8_lossy(&stderr)
            ));
        }
        if !stderr.is_empty() {
            return Err(format!(
                "managed {} worker emitted stderr:\n{}",
                invocation.case.as_str(),
                String::from_utf8_lossy(&stderr)
            ));
        }
        let mut state = self
            .state
            .try_borrow_mut()
            .map_err(|_| "scenario managed-coreclr state is already borrowed".to_owned())?;
        if state.closed {
            return Err("scenario managed-coreclr adapter is closed".to_owned());
        }
        if state.completed_case.is_some() {
            return Err("scenario managed-coreclr worker completed more than once".to_owned());
        }
        if invocation.result_path != state.result_path {
            return Err("managed worker invocation result path changed".to_owned());
        }
        state.validate()?;
        let artifact = read_strict_result(
            &invocation.result_path,
            &state.filesystem_root,
            invocation.case,
            state.clock,
        )?;
        state.completed_case = Some(invocation.case);
        Ok(artifact)
    }
}

impl ManagedWorkerCase {
    #[allow(
        dead_code,
        reason = "consumed by the managed Gherkin binding landed after adapter ownership"
    )]
    const fn reviewed_clock(self) -> ManagedClockArtifact {
        ManagedClockArtifact::reviewed_for(self)
    }
}

fn installed_clock(clock: ClockControl) -> Result<ManagedClockArtifact, String> {
    match clock {
        ClockControl::None => Ok(ManagedClockArtifact::None),
        ClockControl::Fixed(timestep) => {
            let seconds = fixed_timestep_seconds(timestep)?;
            Ok(ManagedClockArtifact::FixedSeconds {
                seconds_bits: seconds.to_bits(),
            })
        }
        ClockControl::Wall => Err("managed-coreclr does not consume the wall clock".to_owned()),
    }
}

#[allow(
    dead_code,
    reason = "consumed by the managed Gherkin binding landed after adapter ownership"
)]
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
        .map_err(|error| format!("create managed worker {stream} capture: {error}"))
}

#[allow(
    dead_code,
    reason = "consumed by the managed Gherkin binding landed after adapter ownership"
)]
fn read_output(path: &Path, label: &str) -> Result<Vec<u8>, String> {
    read_bounded_nofollow_regular_file(path, label, OUTPUT_LIMIT, None)
        .map_err(|error| error.to_string())
}

fn validate_workspace(filesystem_root: &Path, scenario_root: &Path) -> Result<(), String> {
    if !filesystem_root.is_dir() {
        return Err(format!(
            "managed-coreclr filesystem root {} is not an installed scenario directory",
            filesystem_root.display()
        ));
    }
    if !scenario_root.is_dir() || !filesystem_root.starts_with(scenario_root) {
        return Err(format!(
            "managed-coreclr scenario root {} does not own workspace root {}",
            scenario_root.display(),
            filesystem_root.display()
        ));
    }
    Ok(())
}

fn exact_leases(
    decision: &CapabilityExecutionDecision,
) -> Result<
    (
        &CapabilityProbeLease,
        &CapabilityProbeLease,
        &CapabilityProbeLease,
    ),
    String,
> {
    if !decision.qualifies_execution() {
        return Err(format!(
            "managed-coreclr requires an available capability decision, observed {:?}",
            decision.status()
        ));
    }
    let mut native_ffi = None;
    let mut dotnet = None;
    let mut containment = None;
    let mut unexpected = Vec::new();
    for lease in decision.available_leases() {
        match lease.capability() {
            ScenarioCapability::NativeFfi if native_ffi.replace(lease).is_none() => {}
            ScenarioCapability::Dotnet if dotnet.replace(lease).is_none() => {}
            ScenarioCapability::CompleteDescendantContainment
                if containment.replace(lease).is_none() => {}
            capability => unexpected.push(capability.as_str()),
        }
    }
    match (native_ffi, dotnet, containment, unexpected.is_empty()) {
        (Some(native_ffi), Some(dotnet), Some(containment), true) => {
            Ok((native_ffi, dotnet, containment))
        }
        _ => Err(format!(
            "managed-coreclr requires exactly one native-ffi, one dotnet, and one \
             complete-descendant-containment lease; unexpected or duplicate leases: \
             {unexpected:?}"
        )),
    }
}

fn dotnet_root(lease: &CapabilityProbeLease) -> Result<PathBuf, String> {
    let CapabilityProbeFacts::Dotnet { host_path, .. } = lease.facts() else {
        return Err("retained dotnet lease has the wrong fact type".to_owned());
    };
    let canonical = host_path
        .canonicalize()
        .map_err(|error| format!("canonicalize retained hostfxr path: {error}"))?;
    if canonical != *host_path {
        return Err("retained hostfxr path is not canonical".to_owned());
    }
    let version_root = canonical
        .parent()
        .ok_or_else(|| "retained hostfxr path has no version directory".to_owned())?;
    let fxr_root = version_root
        .parent()
        .filter(|path| path.file_name().and_then(|name| name.to_str()) == Some("fxr"))
        .ok_or_else(|| "retained hostfxr path is not under host/fxr/<version>".to_owned())?;
    let host_root = fxr_root
        .parent()
        .filter(|path| path.file_name().and_then(|name| name.to_str()) == Some("host"))
        .ok_or_else(|| "retained hostfxr path is not under a host directory".to_owned())?;
    host_root
        .parent()
        .map(Path::to_owned)
        .ok_or_else(|| "retained hostfxr path has no dotnet root".to_owned())
}

fn validate_dotnet_root(lease: &CapabilityProbeLease, expected_root: &Path) -> Result<(), String> {
    let observed = dotnet_root(lease)?;
    if observed != expected_root {
        return Err(format!(
            "retained dotnet root changed from {} to {}",
            expected_root.display(),
            observed.display()
        ));
    }
    Ok(())
}

impl ScenarioScope {
    pub fn install_managed_coreclr(&mut self) -> Result<(), String> {
        let (declared, clock, randomness, decision) = {
            let plan = self.plan.as_ref().ok_or_else(|| {
                "managed-coreclr installation requires a scenario plan".to_owned()
            })?;
            (
                plan.metadata().adapters.clone(),
                plan.metadata().clock,
                plan.metadata().randomness,
                plan.capability_decision().clone(),
            )
        };
        if !declared.contains(&ScenarioAdapter::ManagedCoreclr) {
            return Err(self.installed_adapters.reject(
                "adapter `managed-coreclr` was installed but is not declared by the reviewed scenario",
            ));
        }
        if self.managed_coreclr.is_some() {
            return Err(self
                .installed_adapters
                .reject("adapter `managed-coreclr` was installed more than once"));
        }
        let Some((filesystem_root, scenario_root)) = self.workspace_paths() else {
            return Err(self
                .installed_adapters
                .reject("managed-coreclr installation requires an installed scenario workspace"));
        };
        let filesystem_root = filesystem_root.to_owned();
        let scenario_root = scenario_root.to_owned();
        let adapter = match ManagedCoreclrAdapter::install(
            clock,
            randomness,
            &filesystem_root,
            &scenario_root,
            &decision,
            &mut self.cleanup_resources,
        ) {
            Ok(adapter) => adapter,
            Err(error) => {
                let error = format!("install adapter `managed-coreclr`: {error}");
                self.installed_adapters.reject(error.clone());
                return Err(error);
            }
        };
        self.installed_adapters
            .record(&declared, ScenarioAdapter::ManagedCoreclr)?;
        self.managed_coreclr = Some(adapter);
        Ok(())
    }

    pub fn managed_coreclr(&self) -> Result<&ManagedCoreclrAdapter, String> {
        self.managed_coreclr
            .as_ref()
            .ok_or_else(|| "managed-coreclr adapter is not installed".to_owned())
    }
}

#[cfg(test)]
#[path = "managed_coreclr/tests.rs"]
mod tests;

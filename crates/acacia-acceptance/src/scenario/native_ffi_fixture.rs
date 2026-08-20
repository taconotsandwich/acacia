use std::{
    cell::RefCell,
    fs::{self, OpenOptions},
    io::Write as _,
    path::{Path, PathBuf},
    process::Command,
    rc::Rc,
};

use acacia_asset::Sha256Digest;

use super::{
    prepare_command_environment, set_controlled_command_path, ScenarioAdapterResources,
    ScenarioScope,
};
use crate::{
    bounded_file::read_bounded_nofollow_regular_file,
    executable_artifact::{ExecutableRole, HostedExecutableArtifact, RequiredExecutableArtifact},
    CapabilityExecutionDecision, CapabilityProbeLease, ScenarioAdapter, ScenarioCapability,
};

const RESOURCE_NAME: &str = "native-ffi-fixture";
const FIXTURE_ROOT_NAME: &str = "native-ffi-fixture";
const PLUGIN_MANIFEST: &[u8] = br#"[package]
name = "acacia-acceptance-native-script-probe"
version = "0.1.0"
edition = "2021"

[workspace]

[lib]
crate-type = ["cdylib"]
"#;

struct NativeFfiFixtureState {
    retained_worker: RequiredExecutableArtifact,
    hosted_worker: HostedExecutableArtifact,
    retained_probe: RequiredExecutableArtifact,
    hosted_probe: HostedExecutableArtifact,
    native_ffi: CapabilityProbeLease,
    containment: CapabilityProbeLease,
    plugin_manifest: PathBuf,
    closed: bool,
}

impl NativeFfiFixtureState {
    fn validate(&self) -> Result<(), String> {
        self.native_ffi
            .native_ffi_marker()
            .map_err(|error| format!("validate retained native-FFI lease: {error}"))?;
        self.containment
            .validate_complete_descendant_containment()
            .map_err(|error| format!("validate retained process-containment lease: {error}"))?;
        self.retained_worker
            .validate_unchanged()
            .map_err(|error| format!("validate retained acceptance test executable: {error}"))?;
        self.hosted_worker
            .validate_unchanged(&self.retained_worker)
            .map_err(|error| format!("validate hosted acceptance test executable: {error}"))?;
        self.retained_probe
            .validate_unchanged()
            .map_err(|error| format!("validate retained native-script probe: {error}"))?;
        self.hosted_probe
            .validate_unchanged(&self.retained_probe)
            .map_err(|error| format!("validate hosted native-script probe: {error}"))?;
        let manifest = read_bounded_nofollow_regular_file(
            &self.plugin_manifest,
            "native-script probe manifest",
            PLUGIN_MANIFEST.len() as u64,
            Some(PLUGIN_MANIFEST.len() as u64),
        )
        .map_err(|error| error.to_string())?;
        if manifest != PLUGIN_MANIFEST {
            return Err("hosted native-script probe manifest changed".to_owned());
        }
        Ok(())
    }

    fn close(&mut self) -> Result<(), String> {
        if self.closed {
            return Err("scenario native-FFI fixture was already closed".to_owned());
        }
        self.validate()?;
        self.closed = true;
        Ok(())
    }
}

pub(crate) struct NativeFfiFixture {
    state: Rc<RefCell<NativeFfiFixtureState>>,
    filesystem_root: PathBuf,
    plugin_root: PathBuf,
}

impl std::fmt::Debug for NativeFfiFixture {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let open = self.state.try_borrow().is_ok_and(|state| !state.closed);
        formatter
            .debug_struct("NativeFfiFixture")
            .field("filesystem_root", &self.filesystem_root)
            .field("plugin_root", &self.plugin_root)
            .field("open", &open)
            .finish()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[allow(
    dead_code,
    reason = "consumed by the native-script acceptance binding landed after fixture ownership"
)]
pub(crate) struct NativeFfiFixtureIdentity {
    pub(crate) worker_source_path: PathBuf,
    pub(crate) worker_hosted_path: PathBuf,
    pub(crate) worker_byte_length: u64,
    pub(crate) worker_sha256: Sha256Digest,
    pub(crate) probe_source_path: PathBuf,
    pub(crate) probe_hosted_path: PathBuf,
    pub(crate) probe_byte_length: u64,
    pub(crate) probe_sha256: Sha256Digest,
}

impl NativeFfiFixture {
    fn install(
        filesystem_root: &Path,
        scenario_root: &Path,
        decision: &CapabilityExecutionDecision,
        resources: &mut ScenarioAdapterResources,
    ) -> Result<Self, String> {
        validate_owned_workspace(filesystem_root, scenario_root)?;
        let (native_ffi, containment) = exact_leases(decision)?;
        native_ffi
            .native_ffi_marker()
            .map_err(|error| format!("validate native-FFI lease: {error}"))?;
        containment
            .validate_complete_descendant_containment()
            .map_err(|error| format!("validate process-containment lease: {error}"))?;

        let retained_worker =
            RequiredExecutableArtifact::from_environment(ExecutableRole::AcceptanceTest)
                .map_err(|error| format!("capture exact acceptance test executable: {error}"))?;
        let retained_probe =
            RequiredExecutableArtifact::from_environment(ExecutableRole::NativeScriptProbe)
                .map_err(|error| format!("capture exact native-script probe: {error}"))?;

        let fixture_root = create_owned_directory(scenario_root, FIXTURE_ROOT_NAME)?;
        let bin_root = create_owned_directory(&fixture_root, "bin")?;
        let plugin_root = create_owned_directory(&fixture_root, "plugin")?;
        let target_root = create_owned_directory(&plugin_root, "target")?;
        let output_root = create_owned_directory(&target_root, "debug")?;
        let plugin_manifest = plugin_root.join("Cargo.toml");
        write_plugin_manifest(&plugin_manifest)?;

        let hosted_worker = retained_worker
            .copy_into(&bin_root)
            .map_err(|error| format!("host exact acceptance test executable: {error}"))?;
        let hosted_probe = retained_probe
            .copy_into(&output_root)
            .map_err(|error| format!("host exact native-script probe: {error}"))?;
        let state = Rc::new(RefCell::new(NativeFfiFixtureState {
            retained_worker,
            hosted_worker,
            retained_probe,
            hosted_probe,
            native_ffi: native_ffi.clone(),
            containment: containment.clone(),
            plugin_manifest,
            closed: false,
        }));
        let close_state = Rc::clone(&state);
        resources.register(RESOURCE_NAME, move || {
            let mut state = close_state.try_borrow_mut().map_err(|_| {
                "scenario native-FFI fixture is still borrowed during close".to_owned()
            })?;
            state.close()
        })?;
        Ok(Self {
            state,
            filesystem_root: filesystem_root.to_owned(),
            plugin_root,
        })
    }

    #[allow(
        dead_code,
        reason = "consumed by the native-script acceptance binding landed after fixture ownership"
    )]
    pub(crate) fn command(&self) -> Result<Command, String> {
        let executable = {
            let state = self
                .state
                .try_borrow()
                .map_err(|_| "scenario native-FFI fixture is mutably borrowed".to_owned())?;
            if state.closed {
                return Err("scenario native-FFI fixture is closed".to_owned());
            }
            state.validate()?;
            state.hosted_worker.canonical_path().to_owned()
        };
        let mut command = Command::new(executable);
        prepare_command_environment(&mut command, &self.filesystem_root)?;
        set_controlled_command_path(&mut command, &[])?;
        Ok(command)
    }

    #[allow(
        dead_code,
        reason = "consumed by the native-script acceptance binding landed after fixture ownership"
    )]
    pub(crate) fn plugin_root(&self) -> Result<PathBuf, String> {
        let state = self
            .state
            .try_borrow()
            .map_err(|_| "scenario native-FFI fixture is mutably borrowed".to_owned())?;
        if state.closed {
            return Err("scenario native-FFI fixture is closed".to_owned());
        }
        state.validate()?;
        Ok(self.plugin_root.clone())
    }

    #[allow(
        dead_code,
        reason = "consumed by the native-script acceptance binding landed after fixture ownership"
    )]
    pub(crate) fn identity(&self) -> Result<NativeFfiFixtureIdentity, String> {
        let state = self
            .state
            .try_borrow()
            .map_err(|_| "scenario native-FFI fixture is mutably borrowed".to_owned())?;
        if state.closed {
            return Err("scenario native-FFI fixture is closed".to_owned());
        }
        state.validate()?;
        Ok(NativeFfiFixtureIdentity {
            worker_source_path: state.retained_worker.canonical_path().to_owned(),
            worker_hosted_path: state.hosted_worker.canonical_path().to_owned(),
            worker_byte_length: state.retained_worker.byte_length(),
            worker_sha256: state.retained_worker.sha256().clone(),
            probe_source_path: state.retained_probe.canonical_path().to_owned(),
            probe_hosted_path: state.hosted_probe.canonical_path().to_owned(),
            probe_byte_length: state.retained_probe.byte_length(),
            probe_sha256: state.retained_probe.sha256().clone(),
        })
    }
}

impl ScenarioScope {
    pub(crate) fn install_native_ffi_fixture(&mut self) -> Result<(), String> {
        if self.native_ffi_fixture.is_some() {
            return Err("native-FFI fixture was installed more than once".to_owned());
        }
        let (declares_runtime_play, declares_native_ffi, decision) = {
            let plan = self.plan.as_ref().ok_or_else(|| {
                "native-FFI fixture installation requires a scenario plan".to_owned()
            })?;
            (
                plan.metadata()
                    .adapters
                    .contains(&ScenarioAdapter::RuntimePlay),
                plan.metadata()
                    .capabilities
                    .contains(&ScenarioCapability::NativeFfi),
                plan.capability_decision().clone(),
            )
        };
        if !declares_runtime_play || !declares_native_ffi {
            return Err(
                "native-FFI fixture requires reviewed runtime-play and native-ffi declarations"
                    .to_owned(),
            );
        }
        let Some((filesystem_root, scenario_root)) = self.workspace_paths() else {
            return Err("native-FFI fixture requires an installed scenario workspace".to_owned());
        };
        let filesystem_root = filesystem_root.to_owned();
        let scenario_root = scenario_root.to_owned();
        let fixture = NativeFfiFixture::install(
            &filesystem_root,
            &scenario_root,
            &decision,
            &mut self.cleanup_resources,
        )
        .map_err(|error| format!("install native-FFI fixture: {error}"))?;
        self.native_ffi_fixture = Some(fixture);
        Ok(())
    }

    #[allow(
        dead_code,
        reason = "consumed by the native-script acceptance binding landed after fixture ownership"
    )]
    pub(crate) fn native_ffi_fixture(&self) -> Result<&NativeFfiFixture, String> {
        self.native_ffi_fixture
            .as_ref()
            .ok_or_else(|| "native-FFI fixture is not installed".to_owned())
    }
}

fn exact_leases(
    decision: &CapabilityExecutionDecision,
) -> Result<(&CapabilityProbeLease, &CapabilityProbeLease), String> {
    if !decision.qualifies_execution() {
        return Err(format!(
            "native-FFI fixture requires an available capability decision, observed {:?}",
            decision.status()
        ));
    }
    let mut native_ffi = None;
    let mut containment = None;
    let mut unexpected = Vec::new();
    for lease in decision.available_leases() {
        match lease.capability() {
            ScenarioCapability::NativeFfi if native_ffi.replace(lease).is_none() => {}
            ScenarioCapability::CompleteDescendantContainment
                if containment.replace(lease).is_none() => {}
            capability => unexpected.push(capability.as_str()),
        }
    }
    match (native_ffi, containment, unexpected.is_empty()) {
        (Some(native_ffi), Some(containment), true) => Ok((native_ffi, containment)),
        _ => Err(format!(
            "native-FFI fixture requires exactly one native-ffi and one \
             complete-descendant-containment lease; unexpected or duplicate leases: \
             {unexpected:?}"
        )),
    }
}

fn validate_owned_workspace(filesystem_root: &Path, scenario_root: &Path) -> Result<(), String> {
    if !filesystem_root.is_dir() {
        return Err(format!(
            "native-FFI filesystem root {} is not an installed scenario directory",
            filesystem_root.display()
        ));
    }
    if !scenario_root.is_dir() || !filesystem_root.starts_with(scenario_root) {
        return Err(format!(
            "native-FFI scenario root {} does not own workspace root {}",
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
            "create native-FFI fixture directory {}: {error}",
            path.display()
        )
    })?;
    let canonical = path.canonicalize().map_err(|error| {
        format!(
            "canonicalize native-FFI fixture directory {}: {error}",
            path.display()
        )
    })?;
    if canonical != path {
        return Err(format!(
            "native-FFI fixture directory {} resolved to {}",
            path.display(),
            canonical.display()
        ));
    }
    Ok(canonical)
}

fn write_plugin_manifest(path: &Path) -> Result<(), String> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;

        options.custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW);
    }
    let mut file = options.open(path).map_err(|error| {
        format!(
            "create native-script probe manifest {}: {error}",
            path.display()
        )
    })?;
    file.write_all(PLUGIN_MANIFEST).map_err(|error| {
        format!(
            "write native-script probe manifest {}: {error}",
            path.display()
        )
    })?;
    file.sync_all().map_err(|error| {
        format!(
            "sync native-script probe manifest {}: {error}",
            path.display()
        )
    })
}

#[cfg(test)]
#[path = "../tests/scenario/native_ffi_fixture/mod.rs"]
mod tests;

use std::{
    cell::{Ref, RefCell},
    fmt,
    path::{Path, PathBuf},
    rc::Rc,
};

use acacia_asset::ImportTarget;
use acacia_import::{HostPluginRole, ProjectImportService};

use super::{
    InstalledAdapterReport, InstalledClockControl, InstalledRandomnessControl,
    ScenarioAdapterResources,
};
use crate::{
    CapabilityExecutionDecision, CapabilityProbeLease, ClockControl, RandomnessControl,
    ScenarioAdapter, ScenarioCapability,
    executable_artifact::{ExecutableRole, HostedExecutableArtifact, RequiredExecutableArtifact},
    scenario::ScenarioScope,
};

const RESOURCE_NAME: &str = "import-process";

struct ImportProcessState {
    retained: RequiredExecutableArtifact,
    hosted: HostedExecutableArtifact,
    unix_host: CapabilityProbeLease,
    containment: CapabilityProbeLease,
    service: Option<ProjectImportService>,
    closed: bool,
}

impl ImportProcessState {
    fn validate(&self) -> Result<(), String> {
        self.unix_host
            .unix_editor_host()
            .map_err(|error| format!("validate retained Unix-editor lease: {error}"))?;
        self.containment
            .validate_complete_descendant_containment()
            .map_err(|error| format!("validate retained process-containment lease: {error}"))?;
        self.retained
            .validate_unchanged()
            .map_err(|error| format!("validate retained import worker: {error}"))?;
        self.hosted
            .validate_unchanged(&self.retained)
            .map_err(|error| format!("validate hosted import worker: {error}"))
    }

    fn close(&mut self) -> Result<(), String> {
        if self.closed {
            return Err("scenario import-process adapter was already closed".to_owned());
        }
        drop(self.service.take());
        self.validate()?;
        self.closed = true;
        Ok(())
    }
}

pub struct ImportProcessAdapter {
    state: Rc<RefCell<ImportProcessState>>,
    filesystem_root: PathBuf,
}

impl fmt::Debug for ImportProcessAdapter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (open, service_open, executable) =
            self.state
                .try_borrow()
                .map_or((false, false, None), |state| {
                    (
                        !state.closed,
                        state.service.is_some(),
                        Some(state.hosted.canonical_path().to_path_buf()),
                    )
                });
        formatter
            .debug_struct("ImportProcessAdapter")
            .field("filesystem_root", &self.filesystem_root)
            .field("open", &open)
            .field("service_open", &service_open)
            .field("executable", &executable)
            .finish()
    }
}

impl ImportProcessAdapter {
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
            return Err("import-process has no clock consumer or readback".to_owned());
        }
        if randomness != RandomnessControl::None {
            return Err("import-process has no random-seed consumer or readback".to_owned());
        }
        let (unix_host, containment) = exact_leases(decision)?;
        unix_host
            .unix_editor_host()
            .map_err(|error| format!("validate Unix-editor lease: {error}"))?;
        containment
            .validate_complete_descendant_containment()
            .map_err(|error| format!("validate process-containment lease: {error}"))?;
        let retained = resources
            .executables()
            .capture(ExecutableRole::ImportWorker)
            .map_err(|error| format!("capture exact import worker: {error}"))?;
        let hosted = retained
            .copy_into(scenario_root)
            .map_err(|error| format!("host exact import worker: {error}"))?;
        let state = Rc::new(RefCell::new(ImportProcessState {
            retained,
            hosted,
            unix_host: unix_host.clone(),
            containment: containment.clone(),
            service: None,
            closed: false,
        }));
        let close_state = Rc::clone(&state);
        resources.register(RESOURCE_NAME, move || {
            let mut state = close_state.try_borrow_mut().map_err(|_| {
                "scenario import-process service is still borrowed during close".to_owned()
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
            ScenarioAdapter::ImportProcess,
            self.filesystem_root.clone(),
            InstalledAdapterReport::SHARED_SCENARIO_WORKSPACE,
            InstalledClockControl::None,
            InstalledRandomnessControl::None,
        )
    }

    pub(in crate::scenario) fn open_service(
        &self,
        role: HostPluginRole,
        target: &ImportTarget,
    ) -> Result<(), String> {
        let mut state = self
            .state
            .try_borrow_mut()
            .map_err(|_| "scenario import-process service is already borrowed".to_owned())?;
        if state.closed {
            return Err("scenario import-process adapter is closed".to_owned());
        }
        if state.service.is_some() {
            return Err("scenario import-process service was opened more than once".to_owned());
        }
        state.validate()?;
        let service = ProjectImportService::open_with_worker(
            &self.filesystem_root,
            role,
            target,
            state.hosted.canonical_path(),
        )
        .map_err(|error| format!("open exact scenario import worker: {error}"))?;
        state.service = Some(service);
        Ok(())
    }

    pub(in crate::scenario) fn service(&self) -> Result<Ref<'_, ProjectImportService>, String> {
        let state = self
            .state
            .try_borrow()
            .map_err(|_| "scenario import-process service is mutably borrowed".to_owned())?;
        if state.closed {
            return Err("scenario import-process adapter is closed".to_owned());
        }
        state.validate()?;
        if state.service.is_none() {
            return Err("scenario import-process service is not open".to_owned());
        }
        Ok(Ref::map(state, |state| {
            state
                .service
                .as_ref()
                .expect("import service presence was checked before mapping")
        }))
    }

    pub fn worker_path(&self) -> Result<PathBuf, String> {
        let state = self
            .state
            .try_borrow()
            .map_err(|_| "scenario import-process service is mutably borrowed".to_owned())?;
        if state.closed {
            return Err("scenario import-process adapter is closed".to_owned());
        }
        state.validate()?;
        Ok(state.hosted.canonical_path().to_owned())
    }
}

fn validate_workspace(filesystem_root: &Path, scenario_root: &Path) -> Result<(), String> {
    if !filesystem_root.is_dir() {
        return Err(format!(
            "import-process filesystem root {} is not an installed scenario directory",
            filesystem_root.display()
        ));
    }
    if !scenario_root.is_dir() || !filesystem_root.starts_with(scenario_root) {
        return Err(format!(
            "import-process scenario root {} does not own workspace root {}",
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
            "import-process requires an available capability decision, observed {:?}",
            decision.status()
        ));
    }
    let mut unix_host = None;
    let mut containment = None;
    let mut unexpected = Vec::new();
    for lease in decision.available_leases() {
        match lease.capability() {
            ScenarioCapability::UnixEditorHost if unix_host.replace(lease).is_none() => {}
            ScenarioCapability::CompleteDescendantContainment
                if containment.replace(lease).is_none() => {}
            capability => unexpected.push(capability.as_str()),
        }
    }
    match (unix_host, containment, unexpected.is_empty()) {
        (Some(unix_host), Some(containment), true) => Ok((unix_host, containment)),
        _ => Err(format!(
            "import-process requires exactly one Unix-editor and one \
             complete-descendant-containment lease; unexpected or duplicate leases: \
             {unexpected:?}"
        )),
    }
}

impl ScenarioScope {
    pub fn install_import_process(&mut self) -> Result<(), String> {
        let (declared, clock, randomness, decision) = {
            let plan = self
                .plan
                .as_ref()
                .ok_or_else(|| "import-process installation requires a scenario plan".to_owned())?;
            (
                plan.metadata().adapters.clone(),
                plan.metadata().clock,
                plan.metadata().randomness,
                plan.capability_decision().clone(),
            )
        };
        if !declared.contains(&ScenarioAdapter::ImportProcess) {
            return Err(self.installed_adapters.reject(
                "adapter `import-process` was installed but is not declared by the reviewed \
                 scenario",
            ));
        }
        if self.import_process.is_some() {
            return Err(self
                .installed_adapters
                .reject("adapter `import-process` was installed more than once"));
        }
        let Some((filesystem_root, scenario_root)) = self.workspace_paths() else {
            return Err(self
                .installed_adapters
                .reject("import-process installation requires an installed scenario workspace"));
        };
        let filesystem_root = filesystem_root.to_owned();
        let scenario_root = scenario_root.to_owned();
        let adapter = match ImportProcessAdapter::install(
            clock,
            randomness,
            &filesystem_root,
            &scenario_root,
            &decision,
            &mut self.cleanup_resources,
        ) {
            Ok(adapter) => adapter,
            Err(error) => {
                let error = format!("install adapter `import-process`: {error}");
                self.installed_adapters.reject(error.clone());
                return Err(error);
            }
        };
        self.installed_adapters
            .record(&declared, ScenarioAdapter::ImportProcess)?;
        self.import_process = Some(adapter);
        Ok(())
    }

    pub fn import_process(&self) -> Result<&ImportProcessAdapter, String> {
        self.import_process
            .as_ref()
            .ok_or_else(|| "import-process adapter is not installed".to_owned())
    }
}

#[cfg(test)]
#[path = "../../tests/scenario/adapters/import_process/mod.rs"]
mod tests;

use std::{
    cell::RefCell,
    fmt,
    path::{Path, PathBuf},
    process::Command,
    rc::Rc,
};

use super::{
    InstalledAdapterReport, InstalledClockControl, InstalledRandomnessControl,
    ScenarioAdapterResources, prepare_command_environment, set_controlled_command_path,
};
use crate::{
    CapabilityExecutionDecision, CapabilityProbeLease, ClockControl, RandomnessControl,
    ScenarioAdapter, ScenarioCapability,
    executable_artifact::{ExecutableRole, HostedExecutableArtifact, RequiredExecutableArtifact},
    scenario::ScenarioScope,
};

const RESOURCE_NAME: &str = "editor-ui";
const HIERARCHY_DRIVER_ARGUMENT: &str = "--acceptance-hierarchy-callback-driver";

struct EditorUiState {
    retained_driver: RequiredExecutableArtifact,
    hosted_driver: HostedExecutableArtifact,
    retained_import_worker: RequiredExecutableArtifact,
    hosted_import_worker: HostedExecutableArtifact,
    unix_host: CapabilityProbeLease,
    containment: CapabilityProbeLease,
    closed: bool,
}

impl EditorUiState {
    fn validate(&self) -> Result<(), String> {
        self.unix_host
            .unix_editor_host()
            .map_err(|error| format!("validate retained Unix-editor lease: {error}"))?;
        self.containment
            .validate_complete_descendant_containment()
            .map_err(|error| format!("validate retained process-containment lease: {error}"))?;
        self.retained_driver
            .validate_unchanged()
            .map_err(|error| format!("validate retained editor UI driver: {error}"))?;
        self.hosted_driver
            .validate_unchanged(&self.retained_driver)
            .map_err(|error| format!("validate hosted editor UI driver: {error}"))?;
        self.retained_import_worker
            .validate_unchanged()
            .map_err(|error| format!("validate retained editor import worker: {error}"))?;
        self.hosted_import_worker
            .validate_unchanged(&self.retained_import_worker)
            .map_err(|error| format!("validate hosted editor import worker: {error}"))
    }

    fn close(&mut self) -> Result<(), String> {
        if self.closed {
            return Err("scenario editor-ui adapter was already closed".to_owned());
        }
        self.validate()?;
        self.closed = true;
        Ok(())
    }
}

pub struct EditorUiAdapter {
    state: Rc<RefCell<EditorUiState>>,
    filesystem_root: PathBuf,
}

impl fmt::Debug for EditorUiAdapter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (open, driver, import_worker) =
            self.state
                .try_borrow()
                .map_or((false, None, None), |state| {
                    (
                        !state.closed,
                        Some(state.hosted_driver.canonical_path().to_path_buf()),
                        Some(state.hosted_import_worker.canonical_path().to_path_buf()),
                    )
                });
        formatter
            .debug_struct("EditorUiAdapter")
            .field("filesystem_root", &self.filesystem_root)
            .field("open", &open)
            .field("driver", &driver)
            .field("import_worker", &import_worker)
            .finish()
    }
}

impl EditorUiAdapter {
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
            return Err("editor-ui has no clock consumer or readback".to_owned());
        }
        if randomness != RandomnessControl::None {
            return Err("editor-ui has no random-seed consumer or readback".to_owned());
        }
        let (unix_host, containment) = exact_leases(decision)?;
        unix_host
            .unix_editor_host()
            .map_err(|error| format!("validate Unix-editor lease: {error}"))?;
        containment
            .validate_complete_descendant_containment()
            .map_err(|error| format!("validate process-containment lease: {error}"))?;
        let retained_driver =
            RequiredExecutableArtifact::from_environment(ExecutableRole::EditorUiDriver)
                .map_err(|error| format!("capture exact editor UI driver: {error}"))?;
        let retained_import_worker =
            RequiredExecutableArtifact::from_environment(ExecutableRole::ImportWorker)
                .map_err(|error| format!("capture exact editor import worker: {error}"))?;
        let hosted_driver = retained_driver
            .copy_into(scenario_root)
            .map_err(|error| format!("host exact editor UI driver: {error}"))?;
        let hosted_import_worker = retained_import_worker
            .copy_into(scenario_root)
            .map_err(|error| format!("host exact editor import worker: {error}"))?;
        let state = Rc::new(RefCell::new(EditorUiState {
            retained_driver,
            hosted_driver,
            retained_import_worker,
            hosted_import_worker,
            unix_host: unix_host.clone(),
            containment: containment.clone(),
            closed: false,
        }));
        let close_state = Rc::clone(&state);
        resources.register(RESOURCE_NAME, move || {
            let mut state = close_state.try_borrow_mut().map_err(|_| {
                "scenario editor-ui executable state is still borrowed during close".to_owned()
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
            ScenarioAdapter::EditorUi,
            self.filesystem_root.clone(),
            InstalledAdapterReport::SHARED_SCENARIO_WORKSPACE,
            InstalledClockControl::None,
            InstalledRandomnessControl::None,
        )
    }

    pub fn hierarchy_command(&self) -> Result<Command, String> {
        let (driver, import_worker) = {
            let state = self.state.try_borrow().map_err(|_| {
                "scenario editor-ui executable state is mutably borrowed".to_owned()
            })?;
            if state.closed {
                return Err("scenario editor-ui adapter is closed".to_owned());
            }
            state.validate()?;
            (
                state.hosted_driver.canonical_path().to_path_buf(),
                state.hosted_import_worker.canonical_path().to_path_buf(),
            )
        };
        let mut command = Command::new(driver);
        command.arg(HIERARCHY_DRIVER_ARGUMENT);
        prepare_command_environment(&mut command, &self.filesystem_root)?;
        set_controlled_command_path(&mut command, &[])?;
        command.env(
            ExecutableRole::ImportWorker.environment_variable(),
            import_worker,
        );
        Ok(command)
    }

    pub fn validate_executables(&self) -> Result<(), String> {
        let state = self
            .state
            .try_borrow()
            .map_err(|_| "scenario editor-ui executable state is mutably borrowed".to_owned())?;
        if state.closed {
            return Err("scenario editor-ui adapter is closed".to_owned());
        }
        state.validate()
    }
}

fn validate_workspace(filesystem_root: &Path, scenario_root: &Path) -> Result<(), String> {
    if !filesystem_root.is_dir() {
        return Err(format!(
            "editor-ui filesystem root {} is not an installed scenario directory",
            filesystem_root.display()
        ));
    }
    if !scenario_root.is_dir() || !filesystem_root.starts_with(scenario_root) {
        return Err(format!(
            "editor-ui scenario root {} does not own workspace root {}",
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
            "editor-ui requires an available capability decision, observed {:?}",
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
            "editor-ui requires exactly one Unix-editor and one \
             complete-descendant-containment lease; unexpected or duplicate leases: \
             {unexpected:?}"
        )),
    }
}

impl ScenarioScope {
    pub fn install_editor_ui(&mut self) -> Result<(), String> {
        let (declared, clock, randomness, decision) = {
            let plan = self
                .plan
                .as_ref()
                .ok_or_else(|| "editor-ui installation requires a scenario plan".to_owned())?;
            (
                plan.metadata().adapters.clone(),
                plan.metadata().clock,
                plan.metadata().randomness,
                plan.capability_decision().clone(),
            )
        };
        if !declared.contains(&ScenarioAdapter::EditorUi) {
            return Err(self.installed_adapters.reject(
                "adapter `editor-ui` was installed but is not declared by the reviewed scenario",
            ));
        }
        if self.editor_ui.is_some() {
            return Err(self
                .installed_adapters
                .reject("adapter `editor-ui` was installed more than once"));
        }
        let Some((filesystem_root, scenario_root)) = self.workspace_paths() else {
            return Err(self
                .installed_adapters
                .reject("editor-ui installation requires an installed scenario workspace"));
        };
        let filesystem_root = filesystem_root.to_owned();
        let scenario_root = scenario_root.to_owned();
        let adapter = match EditorUiAdapter::install(
            clock,
            randomness,
            &filesystem_root,
            &scenario_root,
            &decision,
            &mut self.cleanup_resources,
        ) {
            Ok(adapter) => adapter,
            Err(error) => {
                let error = format!("install adapter `editor-ui`: {error}");
                self.installed_adapters.reject(error.clone());
                return Err(error);
            }
        };
        self.installed_adapters
            .record(&declared, ScenarioAdapter::EditorUi)?;
        self.editor_ui = Some(adapter);
        Ok(())
    }

    pub fn editor_ui(&self) -> Result<&EditorUiAdapter, String> {
        self.editor_ui
            .as_ref()
            .ok_or_else(|| "editor-ui adapter is not installed".to_owned())
    }
}

#[cfg(test)]
#[path = "../../tests/scenario/adapters/editor_ui/mod.rs"]
mod tests;

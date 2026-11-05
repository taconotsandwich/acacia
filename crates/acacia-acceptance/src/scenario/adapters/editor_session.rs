use std::{
    cell::{Ref, RefCell, RefMut},
    fmt,
    path::{Path, PathBuf},
    rc::Rc,
};

use acacia_editor::session::EditorSession;

use super::{
    InstalledAdapterReport, InstalledClockControl, InstalledRandomnessControl,
    ScenarioAdapterResources,
};
use crate::{
    CapabilityExecutionDecision, CapabilityProbeLease, ClockControl, RandomnessControl,
    ScenarioAdapter, ScenarioCapability,
    executable_artifact::{ExecutableRole, RequiredExecutableArtifact},
    scenario::ScenarioScope,
};

const RESOURCE_NAME: &str = "editor-session";

struct EditorSessionState {
    retained_import_worker: RequiredExecutableArtifact,
    unix_host: CapabilityProbeLease,
    session: Option<EditorSession>,
    closed: bool,
}

impl EditorSessionState {
    fn validate_code(&self) -> Result<(), String> {
        self.unix_host
            .unix_editor_host()
            .map_err(|error| format!("validate retained Unix-editor lease: {error}"))?;
        self.retained_import_worker
            .validate_unchanged()
            .map_err(|error| format!("validate retained editor import worker: {error}"))?;
        let configured = RequiredExecutableArtifact::from_environment(ExecutableRole::ImportWorker)
            .map_err(|error| format!("recapture configured editor import worker: {error}"))?;
        if configured != self.retained_import_worker {
            return Err(format!(
                "configured editor import worker changed from {} to {}",
                self.retained_import_worker.canonical_path().display(),
                configured.canonical_path().display()
            ));
        }
        Ok(())
    }

    fn validate_open(&self) -> Result<(), String> {
        if self.closed {
            return Err("scenario editor-session adapter is closed".to_owned());
        }
        self.validate_code()?;
        if self.session.is_none() {
            return Err("scenario editor-session has no open session".to_owned());
        }
        Ok(())
    }

    fn close(&mut self) -> Result<(), String> {
        if self.closed {
            return Err("scenario editor-session adapter was already closed".to_owned());
        }
        drop(self.session.take());
        self.validate_code()?;
        self.closed = true;
        Ok(())
    }
}

pub struct EditorSessionAdapter {
    state: Rc<RefCell<EditorSessionState>>,
    filesystem_root: PathBuf,
}

impl fmt::Debug for EditorSessionAdapter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (open, session_open, import_worker) =
            self.state
                .try_borrow()
                .map_or((false, false, None), |state| {
                    (
                        !state.closed,
                        state.session.is_some(),
                        Some(state.retained_import_worker.canonical_path().to_path_buf()),
                    )
                });
        formatter
            .debug_struct("EditorSessionAdapter")
            .field("filesystem_root", &self.filesystem_root)
            .field("open", &open)
            .field("session_open", &session_open)
            .field("import_worker", &import_worker)
            .finish()
    }
}

impl EditorSessionAdapter {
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
            return Err("editor-session has no clock consumer or readback".to_owned());
        }
        if randomness != RandomnessControl::None {
            return Err("editor-session has no random-seed consumer or readback".to_owned());
        }
        let unix_host = exact_unix_host_lease(decision)?.clone();
        unix_host
            .unix_editor_host()
            .map_err(|error| format!("validate Unix-editor lease: {error}"))?;
        let retained_import_worker =
            RequiredExecutableArtifact::from_environment(ExecutableRole::ImportWorker)
                .map_err(|error| format!("capture exact editor import worker: {error}"))?;
        retained_import_worker
            .validate_unchanged()
            .map_err(|error| format!("validate exact editor import worker: {error}"))?;
        let (session, loaded) = EditorSession::open_project(filesystem_root)
            .map_err(|error| format!("open scenario editor project: {error}"))?;
        if loaded.project_dir != filesystem_root {
            return Err(format!(
                "editor-session opened project root {}, expected {}",
                loaded.project_dir.display(),
                filesystem_root.display()
            ));
        }
        let state = Rc::new(RefCell::new(EditorSessionState {
            retained_import_worker,
            unix_host,
            session: Some(session),
            closed: false,
        }));
        let close_state = Rc::clone(&state);
        resources.register(RESOURCE_NAME, move || {
            let mut state = close_state
                .try_borrow_mut()
                .map_err(|_| "scenario editor-session is still borrowed during close".to_owned())?;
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
            ScenarioAdapter::EditorSession,
            self.filesystem_root.clone(),
            InstalledAdapterReport::SHARED_SCENARIO_WORKSPACE,
            InstalledClockControl::None,
            InstalledRandomnessControl::None,
        )
    }

    pub fn session(&self) -> Result<Ref<'_, EditorSession>, String> {
        let state = self
            .state
            .try_borrow()
            .map_err(|_| "scenario editor-session is mutably borrowed".to_owned())?;
        state.validate_open()?;
        Ok(Ref::map(state, |state| {
            state
                .session
                .as_ref()
                .expect("editor session presence was checked before mapping")
        }))
    }

    pub fn session_mut(&self) -> Result<RefMut<'_, EditorSession>, String> {
        let state = self
            .state
            .try_borrow_mut()
            .map_err(|_| "scenario editor-session is already borrowed".to_owned())?;
        state.validate_open()?;
        Ok(RefMut::map(state, |state| {
            state
                .session
                .as_mut()
                .expect("editor session presence was checked before mapping")
        }))
    }

    pub fn reopen(&self) -> Result<(), String> {
        let mut state = self
            .state
            .try_borrow_mut()
            .map_err(|_| "scenario editor-session is already borrowed".to_owned())?;
        state.validate_open()?;
        drop(state.session.take());
        state.validate_code()?;
        let (session, loaded) = EditorSession::open_project(&self.filesystem_root)
            .map_err(|error| format!("reopen scenario editor project: {error}"))?;
        if loaded.project_dir != self.filesystem_root {
            return Err(format!(
                "editor-session reopened project root {}, expected {}",
                loaded.project_dir.display(),
                self.filesystem_root.display()
            ));
        }
        state.session = Some(session);
        Ok(())
    }

    pub fn validate_import_worker(&self) -> Result<(), String> {
        let state = self
            .state
            .try_borrow()
            .map_err(|_| "scenario editor-session is mutably borrowed".to_owned())?;
        state.validate_open()
    }
}

fn validate_workspace(filesystem_root: &Path, scenario_root: &Path) -> Result<(), String> {
    if !filesystem_root.is_dir() {
        return Err(format!(
            "editor-session filesystem root {} is not an installed scenario directory",
            filesystem_root.display()
        ));
    }
    if !scenario_root.is_dir() || !filesystem_root.starts_with(scenario_root) {
        return Err(format!(
            "editor-session scenario root {} does not own workspace root {}",
            scenario_root.display(),
            filesystem_root.display()
        ));
    }
    Ok(())
}

fn exact_unix_host_lease(
    decision: &CapabilityExecutionDecision,
) -> Result<&CapabilityProbeLease, String> {
    if !decision.qualifies_execution() {
        return Err(format!(
            "editor-session requires an available capability decision, observed {:?}",
            decision.status()
        ));
    }
    let unix_leases = decision
        .available_leases()
        .filter(|lease| lease.capability() == ScenarioCapability::UnixEditorHost)
        .collect::<Vec<_>>();
    match unix_leases.as_slice() {
        [lease] => Ok(*lease),
        _ => Err(format!(
            "editor-session requires exactly one Unix-editor-host lease, observed {}",
            unix_leases.len()
        )),
    }
}

impl ScenarioScope {
    pub fn install_editor_session(&mut self) -> Result<(), String> {
        let (declared, clock, randomness, decision) = {
            let plan = self
                .plan
                .as_ref()
                .ok_or_else(|| "editor-session installation requires a scenario plan".to_owned())?;
            (
                plan.metadata().adapters.clone(),
                plan.metadata().clock,
                plan.metadata().randomness,
                plan.capability_decision().clone(),
            )
        };
        if !declared.contains(&ScenarioAdapter::EditorSession) {
            return Err(self.installed_adapters.reject(
                "adapter `editor-session` was installed but is not declared by the reviewed \
                 scenario",
            ));
        }
        if self.editor_session.is_some() {
            return Err(self
                .installed_adapters
                .reject("adapter `editor-session` was installed more than once"));
        }
        let Some((filesystem_root, scenario_root)) = self.workspace_paths() else {
            return Err(self
                .installed_adapters
                .reject("editor-session installation requires an installed scenario workspace"));
        };
        let filesystem_root = filesystem_root.to_owned();
        let scenario_root = scenario_root.to_owned();
        let adapter = match EditorSessionAdapter::install(
            clock,
            randomness,
            &filesystem_root,
            &scenario_root,
            &decision,
            &mut self.cleanup_resources,
        ) {
            Ok(adapter) => adapter,
            Err(error) => {
                let error = format!("install adapter `editor-session`: {error}");
                self.installed_adapters.reject(error.clone());
                return Err(error);
            }
        };
        self.installed_adapters
            .record(&declared, ScenarioAdapter::EditorSession)?;
        self.editor_session = Some(adapter);
        Ok(())
    }

    pub fn editor_session(&self) -> Result<&EditorSessionAdapter, String> {
        self.editor_session
            .as_ref()
            .ok_or_else(|| "editor-session adapter is not installed".to_owned())
    }
}

#[cfg(test)]
#[path = "../../tests/scenario/adapters/editor_session/mod.rs"]
mod tests;

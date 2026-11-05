mod replication;

use std::{
    cell::{Ref, RefCell, RefMut},
    fmt,
    path::{Path, PathBuf},
    rc::Rc,
};

use acacia_net::core::transport::loopback::LoopbackFabric;

pub use replication::{LoopbackCloseStep, LoopbackReplicationSession, LoopbackSetupTransition};

use super::{
    InstalledAdapterReport, InstalledClockControl, InstalledRandomnessControl,
    ScenarioAdapterResources,
};
use crate::scenario::oracles::NetworkHealthProjection;
use crate::{ScenarioAdapter, scenario::ScenarioScope};

const RESOURCE_NAME: &str = "loopback";

struct LoopbackState {
    fabric: Option<LoopbackFabric>,
    replication: Option<LoopbackReplicationSession>,
    close_trace: Vec<LoopbackCloseStep>,
}

impl LoopbackState {
    fn close(&mut self) -> Result<(), String> {
        let mut failures = Vec::new();
        if let Some(mut replication) = self.replication.take() {
            if let Err(error) = replication.shutdown(&mut self.close_trace) {
                failures.push(error);
            }
        }
        let fabric = self
            .fabric
            .take()
            .ok_or_else(|| "scenario loopback fabric was already closed".to_owned())?;
        drop(fabric);
        self.close_trace.push(LoopbackCloseStep::FabricDropped);
        if failures.is_empty() {
            Ok(())
        } else {
            Err(failures.join("; "))
        }
    }
}

/// One deterministic in-memory network fabric owned by a scenario.
pub struct LoopbackAdapter {
    state: Rc<RefCell<LoopbackState>>,
    filesystem_root: PathBuf,
}

impl fmt::Debug for LoopbackAdapter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let open = self
            .state
            .try_borrow()
            .is_ok_and(|state| state.fabric.is_some());
        formatter
            .debug_struct("LoopbackAdapter")
            .field("filesystem_root", &self.filesystem_root)
            .field("open", &open)
            .finish()
    }
}

impl LoopbackAdapter {
    pub(in crate::scenario) fn install(
        filesystem_root: &Path,
        resources: &mut ScenarioAdapterResources,
    ) -> Result<Self, String> {
        if !filesystem_root.is_dir() {
            return Err(format!(
                "loopback filesystem root {} is not an installed scenario directory",
                filesystem_root.display()
            ));
        }

        let state = Rc::new(RefCell::new(LoopbackState {
            fabric: Some(LoopbackFabric::new()),
            replication: None,
            close_trace: Vec::with_capacity(3),
        }));
        let close_state = Rc::clone(&state);
        resources.register(RESOURCE_NAME, move || {
            let mut state = close_state.try_borrow_mut().map_err(|_| {
                "scenario loopback fabric is still borrowed during close".to_owned()
            })?;
            state.close()
        })?;

        Ok(Self {
            state,
            filesystem_root: filesystem_root.to_path_buf(),
        })
    }

    #[must_use]
    pub fn installation(&self) -> InstalledAdapterReport {
        InstalledAdapterReport::observed(
            ScenarioAdapter::Loopback,
            self.filesystem_root.clone(),
            InstalledAdapterReport::SHARED_SCENARIO_WORKSPACE,
            InstalledClockControl::None,
            InstalledRandomnessControl::None,
        )
    }

    pub fn fabric(&self) -> Result<Ref<'_, LoopbackFabric>, String> {
        let state = self
            .state
            .try_borrow()
            .map_err(|_| "scenario loopback fabric is already borrowed".to_owned())?;
        if state.fabric.is_none() {
            return Err("scenario loopback fabric is closed".to_owned());
        }
        Ok(Ref::map(state, |state| {
            state
                .fabric
                .as_ref()
                .expect("loopback fabric presence was checked before mapping")
        }))
    }

    pub fn start_health_replication(
        &self,
        initial_health: NetworkHealthProjection,
    ) -> Result<(), String> {
        let mut state = self
            .state
            .try_borrow_mut()
            .map_err(|_| "scenario loopback fabric is already borrowed".to_owned())?;
        if state.replication.is_some() {
            return Err(
                "scenario loopback replication peers were started more than once".to_owned(),
            );
        }
        let fabric = state
            .fabric
            .as_ref()
            .ok_or_else(|| "scenario loopback fabric is closed".to_owned())?;
        let replication = LoopbackReplicationSession::start(fabric, initial_health)?;
        state.replication = Some(replication);
        Ok(())
    }

    pub fn replication(&self) -> Result<Ref<'_, LoopbackReplicationSession>, String> {
        let state = self
            .state
            .try_borrow()
            .map_err(|_| "scenario loopback state is already borrowed".to_owned())?;
        if state.replication.is_none() {
            return Err("scenario loopback replication peers are not running".to_owned());
        }
        Ok(Ref::map(state, |state| {
            state
                .replication
                .as_ref()
                .expect("loopback replication presence was checked before mapping")
        }))
    }

    pub fn replication_mut(&self) -> Result<RefMut<'_, LoopbackReplicationSession>, String> {
        let state = self
            .state
            .try_borrow_mut()
            .map_err(|_| "scenario loopback state is already borrowed".to_owned())?;
        if state.replication.is_none() {
            return Err("scenario loopback replication peers are not running".to_owned());
        }
        Ok(RefMut::map(state, |state| {
            state
                .replication
                .as_mut()
                .expect("loopback replication presence was checked before mapping")
        }))
    }

    pub fn close_trace(&self) -> Result<Vec<LoopbackCloseStep>, String> {
        let state = self
            .state
            .try_borrow()
            .map_err(|_| "scenario loopback state is already borrowed".to_owned())?;
        Ok(state.close_trace.clone())
    }
}

impl ScenarioScope {
    pub fn install_loopback(&mut self) -> Result<(), String> {
        let declared = self
            .plan
            .as_ref()
            .ok_or_else(|| "loopback installation requires a scenario plan".to_owned())?
            .metadata()
            .adapters
            .clone();
        if !declared.contains(&ScenarioAdapter::Loopback) {
            return Err(self.installed_adapters.reject(
                "adapter `loopback` was installed but is not declared by the reviewed scenario",
            ));
        }
        if self.loopback.is_some() {
            return Err(self
                .installed_adapters
                .reject("adapter `loopback` was installed more than once"));
        }
        let Some((filesystem_root, _)) = self.workspace_paths() else {
            return Err(self
                .installed_adapters
                .reject("loopback installation requires an installed scenario workspace"));
        };
        let filesystem_root = filesystem_root.to_owned();
        let adapter = match LoopbackAdapter::install(&filesystem_root, &mut self.cleanup_resources)
        {
            Ok(adapter) => adapter,
            Err(error) => {
                let error = format!("install adapter `loopback`: {error}");
                self.installed_adapters.reject(error.clone());
                return Err(error);
            }
        };
        self.installed_adapters
            .record(&declared, ScenarioAdapter::Loopback)?;
        self.loopback = Some(adapter);
        Ok(())
    }

    pub fn loopback(&self) -> Result<&LoopbackAdapter, String> {
        self.loopback
            .as_ref()
            .ok_or_else(|| "loopback adapter is not installed".to_owned())
    }
}

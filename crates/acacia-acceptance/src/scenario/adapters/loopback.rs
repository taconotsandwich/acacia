use std::{
    cell::{Ref, RefCell},
    fmt,
    path::{Path, PathBuf},
    rc::Rc,
};

use acacia_net::core::transport::loopback::LoopbackFabric;

use super::{
    InstalledAdapterReport, InstalledClockControl, InstalledRandomnessControl,
    ScenarioAdapterResources,
};
use crate::{scenario::ScenarioScope, ScenarioAdapter};

const RESOURCE_NAME: &str = "loopback";

struct LoopbackState {
    fabric: Option<LoopbackFabric>,
}

impl LoopbackState {
    fn close(&mut self) -> Result<(), String> {
        let fabric = self
            .fabric
            .take()
            .ok_or_else(|| "scenario loopback fabric was already closed".to_owned())?;
        drop(fabric);
        Ok(())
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
        let Some(fixture) = self.fixture.as_ref() else {
            return Err(self
                .installed_adapters
                .reject("loopback installation requires an installed fixture workspace"));
        };
        let filesystem_root = fixture.working_root().to_owned();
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

use std::{
    cell::{Ref, RefCell},
    fmt,
    path::{Path, PathBuf},
    rc::Rc,
};

use acacia_paths::AcaciaPaths;
use acacia_storage::PersistenceManager;

use super::{
    InstalledAdapterReport, InstalledClockControl, InstalledRandomnessControl,
    ScenarioAdapterResources,
};
use crate::{scenario::ScenarioScope, ClockControl, RandomnessControl, ScenarioAdapter};

const RESOURCE_NAME: &str = "persistence-store";

struct PersistenceStoreState {
    manager: Option<PersistenceManager>,
}

impl PersistenceStoreState {
    fn close(&mut self) -> Result<(), String> {
        let manager = self
            .manager
            .take()
            .ok_or_else(|| "scenario persistence store was already closed".to_owned())?;
        drop(manager);
        Ok(())
    }
}

pub struct PersistenceStoreAdapter {
    state: Rc<RefCell<PersistenceStoreState>>,
    filesystem_root: PathBuf,
    storage_root: PathBuf,
    clock: InstalledClockControl,
}

impl fmt::Debug for PersistenceStoreAdapter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let open = self
            .state
            .try_borrow()
            .is_ok_and(|state| state.manager.is_some());
        formatter
            .debug_struct("PersistenceStoreAdapter")
            .field("filesystem_root", &self.filesystem_root)
            .field("storage_root", &self.storage_root)
            .field("clock", &self.clock)
            .field("open", &open)
            .finish()
    }
}

impl PersistenceStoreAdapter {
    pub(in crate::scenario) fn install(
        clock: ClockControl,
        randomness: RandomnessControl,
        filesystem_root: &Path,
        scenario_root: &Path,
        resources: &mut ScenarioAdapterResources,
    ) -> Result<Self, String> {
        if !filesystem_root.is_dir() {
            return Err(format!(
                "persistence-store filesystem root {} is not an installed scenario directory",
                filesystem_root.display()
            ));
        }
        if !scenario_root.is_dir() || !filesystem_root.starts_with(scenario_root) {
            return Err(format!(
                "persistence-store scenario root {} does not own project root {}",
                scenario_root.display(),
                filesystem_root.display()
            ));
        }
        if randomness != RandomnessControl::None {
            return Err(
                "persistence-store has no random-seed input or consuming readback".to_owned(),
            );
        }
        let installed_clock = match clock {
            ClockControl::None => InstalledClockControl::None,
            ClockControl::Wall => InstalledClockControl::Wall,
            ClockControl::Fixed(timestep) => {
                return Err(format!(
                    "persistence-store cannot consume reviewed fixed timestep `{timestep}`"
                ));
            }
        };
        let user_root = scenario_root.join("user");
        let storage_root =
            AcaciaPaths::from_root(&user_root).editor_play_user_data_dir(filesystem_root);
        if !storage_root.starts_with(scenario_root) || storage_root.starts_with(filesystem_root) {
            return Err(format!(
                "persistence-store root {} is not isolated beside project root {}",
                storage_root.display(),
                filesystem_root.display()
            ));
        }
        let state = Rc::new(RefCell::new(PersistenceStoreState {
            manager: Some(PersistenceManager::filesystem(&storage_root, 1)),
        }));
        let close_state = Rc::clone(&state);
        resources.register(RESOURCE_NAME, move || {
            let mut state = close_state.try_borrow_mut().map_err(|_| {
                "scenario persistence store is still borrowed during close".to_owned()
            })?;
            state.close()
        })?;
        Ok(Self {
            state,
            filesystem_root: filesystem_root.to_owned(),
            storage_root,
            clock: installed_clock,
        })
    }

    #[must_use]
    pub fn installation(&self) -> InstalledAdapterReport {
        InstalledAdapterReport::observed(
            ScenarioAdapter::PersistenceStore,
            self.filesystem_root.clone(),
            InstalledAdapterReport::SHARED_SCENARIO_WORKSPACE,
            self.clock,
            InstalledRandomnessControl::None,
        )
    }

    #[must_use]
    pub fn storage_root(&self) -> &Path {
        &self.storage_root
    }

    pub fn manager(&self) -> Result<Ref<'_, PersistenceManager>, String> {
        let state = self
            .state
            .try_borrow()
            .map_err(|_| "scenario persistence store is mutably borrowed".to_owned())?;
        if state.manager.is_none() {
            return Err("scenario persistence store is closed".to_owned());
        }
        Ok(Ref::map(state, |state| {
            state
                .manager
                .as_ref()
                .expect("persistence manager presence was checked before mapping")
        }))
    }
}

impl ScenarioScope {
    pub fn install_persistence_store(&mut self) -> Result<(), String> {
        let (declared, clock, randomness) = {
            let metadata = self
                .plan
                .as_ref()
                .ok_or_else(|| {
                    "persistence-store installation requires a scenario plan".to_owned()
                })?
                .metadata();
            (
                metadata.adapters.clone(),
                metadata.clock,
                metadata.randomness,
            )
        };
        if !declared.contains(&ScenarioAdapter::PersistenceStore) {
            return Err(self.installed_adapters.reject(
                "adapter `persistence-store` was installed but is not declared by the reviewed \
                 scenario",
            ));
        }
        if self.persistence_store.is_some() {
            return Err(self
                .installed_adapters
                .reject("adapter `persistence-store` was installed more than once"));
        }
        let Some((filesystem_root, scenario_root)) = self.workspace_paths() else {
            return Err(self.installed_adapters.reject(
                "persistence-store installation requires an installed scenario workspace",
            ));
        };
        let filesystem_root = filesystem_root.to_owned();
        let scenario_root = scenario_root.to_owned();
        let adapter = match PersistenceStoreAdapter::install(
            clock,
            randomness,
            &filesystem_root,
            &scenario_root,
            &mut self.cleanup_resources,
        ) {
            Ok(adapter) => adapter,
            Err(error) => {
                let error = format!("install adapter `persistence-store`: {error}");
                self.installed_adapters.reject(error.clone());
                return Err(error);
            }
        };
        self.installed_adapters
            .record(&declared, ScenarioAdapter::PersistenceStore)?;
        self.persistence_store = Some(adapter);
        Ok(())
    }

    pub fn persistence_store(&self) -> Result<&PersistenceStoreAdapter, String> {
        self.persistence_store
            .as_ref()
            .ok_or_else(|| "persistence-store adapter is not installed".to_owned())
    }
}

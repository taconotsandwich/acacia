use std::{
    cell::RefCell,
    fmt,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

use acacia_navigation_core::{NavMesh3D, NavMeshQuery3D};

use super::{
    InstalledAdapterReport, InstalledClockControl, InstalledRandomnessControl,
    ScenarioAdapterResources,
};
use crate::{ClockControl, RandomnessControl, ScenarioAdapter, scenario::ScenarioScope};

const RESOURCE_NAME: &str = "navigation-query";

struct NavigationQuerySession {
    mesh: Arc<NavMesh3D>,
    query: NavMeshQuery3D,
}

struct NavigationQueryState {
    session: Option<NavigationQuerySession>,
    closed: bool,
}

impl NavigationQueryState {
    fn close(&mut self) -> Result<(), String> {
        if self.closed {
            return Err("scenario navigation-query adapter was already closed".to_owned());
        }
        self.session = None;
        self.closed = true;
        Ok(())
    }
}

pub struct NavigationQueryAdapter {
    state: Rc<RefCell<NavigationQueryState>>,
    filesystem_root: PathBuf,
}

impl fmt::Debug for NavigationQueryAdapter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (open, mounted) = self.state.try_borrow().map_or((false, false), |state| {
            (!state.closed, state.session.is_some())
        });
        formatter
            .debug_struct("NavigationQueryAdapter")
            .field("filesystem_root", &self.filesystem_root)
            .field("open", &open)
            .field("mounted", &mounted)
            .finish()
    }
}

impl NavigationQueryAdapter {
    pub(in crate::scenario) fn install(
        clock: ClockControl,
        randomness: RandomnessControl,
        filesystem_root: &Path,
        scenario_root: &Path,
        resources: &mut ScenarioAdapterResources,
    ) -> Result<Self, String> {
        if !filesystem_root.is_dir() {
            return Err(format!(
                "navigation-query filesystem root {} is not an installed scenario directory",
                filesystem_root.display()
            ));
        }
        if !scenario_root.is_dir() || !filesystem_root.starts_with(scenario_root) {
            return Err(format!(
                "navigation-query scenario root {} does not own workspace root {}",
                scenario_root.display(),
                filesystem_root.display()
            ));
        }
        if clock != ClockControl::None {
            return Err("navigation-query has no clock consumer or readback".to_owned());
        }
        if randomness != RandomnessControl::None {
            return Err("navigation-query has no random-seed consumer or readback".to_owned());
        }
        let state = Rc::new(RefCell::new(NavigationQueryState {
            session: None,
            closed: false,
        }));
        let close_state = Rc::clone(&state);
        resources.register(RESOURCE_NAME, move || {
            let mut state = close_state.try_borrow_mut().map_err(|_| {
                "scenario navigation query is still borrowed during close".to_owned()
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
            ScenarioAdapter::NavigationQuery,
            self.filesystem_root.clone(),
            InstalledAdapterReport::SHARED_SCENARIO_WORKSPACE,
            InstalledClockControl::None,
            InstalledRandomnessControl::None,
        )
    }

    pub fn mount_mesh(&self, mesh: NavMesh3D) -> Result<(), String> {
        let mesh = Arc::new(mesh);
        let query = NavMeshQuery3D::new(Arc::clone(&mesh));
        let mut state = self
            .state
            .try_borrow_mut()
            .map_err(|_| "scenario navigation query is already borrowed".to_owned())?;
        if state.closed {
            return Err("scenario navigation-query adapter is closed".to_owned());
        }
        if state.session.is_some() {
            return Err("scenario navigation-query adapter mounted more than one mesh".to_owned());
        }
        state.session = Some(NavigationQuerySession { mesh, query });
        Ok(())
    }

    pub fn with_query<T>(
        &self,
        operation: impl FnOnce(&NavMesh3D, &mut NavMeshQuery3D) -> T,
    ) -> Result<T, String> {
        let mut state = self
            .state
            .try_borrow_mut()
            .map_err(|_| "scenario navigation query is already borrowed".to_owned())?;
        if state.closed {
            return Err("scenario navigation-query adapter is closed".to_owned());
        }
        let session = state
            .session
            .as_mut()
            .ok_or_else(|| "scenario navigation-query adapter has no mounted mesh".to_owned())?;
        let mesh = Arc::clone(&session.mesh);
        Ok(operation(&mesh, &mut session.query))
    }
}

impl ScenarioScope {
    pub fn install_navigation_query(&mut self) -> Result<(), String> {
        let (declared, clock, randomness) = {
            let metadata = self
                .plan
                .as_ref()
                .ok_or_else(|| "navigation-query installation requires a scenario plan".to_owned())?
                .metadata();
            (
                metadata.adapters.clone(),
                metadata.clock,
                metadata.randomness,
            )
        };
        if !declared.contains(&ScenarioAdapter::NavigationQuery) {
            return Err(self.installed_adapters.reject(
                "adapter `navigation-query` was installed but is not declared by the reviewed scenario",
            ));
        }
        if self.navigation_query.is_some() {
            return Err(self
                .installed_adapters
                .reject("adapter `navigation-query` was installed more than once"));
        }
        let Some((filesystem_root, scenario_root)) = self.workspace_paths() else {
            return Err(self
                .installed_adapters
                .reject("navigation-query installation requires an installed scenario workspace"));
        };
        let filesystem_root = filesystem_root.to_owned();
        let scenario_root = scenario_root.to_owned();
        let adapter = match NavigationQueryAdapter::install(
            clock,
            randomness,
            &filesystem_root,
            &scenario_root,
            &mut self.cleanup_resources,
        ) {
            Ok(adapter) => adapter,
            Err(error) => {
                let error = format!("install adapter `navigation-query`: {error}");
                self.installed_adapters.reject(error.clone());
                return Err(error);
            }
        };
        self.installed_adapters
            .record(&declared, ScenarioAdapter::NavigationQuery)?;
        self.navigation_query = Some(adapter);
        Ok(())
    }

    pub fn navigation_query(&self) -> Result<&NavigationQueryAdapter, String> {
        self.navigation_query
            .as_ref()
            .ok_or_else(|| "navigation-query adapter is not installed".to_owned())
    }
}

use std::{
    cell::{Ref, RefCell, RefMut},
    fmt,
    path::{Path, PathBuf},
    rc::Rc,
};

use acacia_loader::{AssetServer, LocalProvider};

use super::{
    InstalledAdapterReport, InstalledClockControl, InstalledRandomnessControl,
    ScenarioAdapterResources,
};
use crate::{ScenarioAdapter, scenario::ScenarioScope};

const RESOURCE_NAME: &str = "asset-server";

struct AssetServerState {
    server: Option<AssetServer>,
}

impl AssetServerState {
    fn close(&mut self) -> Result<(), String> {
        let server = self
            .server
            .take()
            .ok_or_else(|| "scenario asset server was already closed".to_owned())?;
        drop(server);
        Ok(())
    }
}

/// A real asset server and filesystem provider owned by one scenario.
///
/// The provider root is observed before the provider is transferred into the
/// server. The shared state exists only so scenario teardown can explicitly
/// drop the server and its internal runtime while retaining a closed adapter
/// handle for lifecycle evidence.
pub struct AssetServerAdapter {
    state: Rc<RefCell<AssetServerState>>,
    filesystem_root: PathBuf,
}

impl fmt::Debug for AssetServerAdapter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let open = self
            .state
            .try_borrow()
            .is_ok_and(|state| state.server.is_some());
        formatter
            .debug_struct("AssetServerAdapter")
            .field("filesystem_root", &self.filesystem_root)
            .field("open", &open)
            .finish()
    }
}

impl AssetServerAdapter {
    pub(in crate::scenario) fn install(
        filesystem_root: &Path,
        resources: &mut ScenarioAdapterResources,
    ) -> Result<Self, String> {
        if !filesystem_root.is_dir() {
            return Err(format!(
                "asset-server filesystem root {} is not an installed scenario directory",
                filesystem_root.display()
            ));
        }

        let provider = LocalProvider::new(filesystem_root.to_path_buf());
        let observed_root = provider.root().to_path_buf();
        if observed_root != filesystem_root {
            return Err(format!(
                "asset-server provider reported filesystem root {}; scenario root is {}",
                observed_root.display(),
                filesystem_root.display()
            ));
        }

        let mut server = AssetServer::new();
        server.add_provider(provider);
        let state = Rc::new(RefCell::new(AssetServerState {
            server: Some(server),
        }));
        let close_state = Rc::clone(&state);
        resources.register(RESOURCE_NAME, move || {
            let mut state = close_state
                .try_borrow_mut()
                .map_err(|_| "scenario asset server is still borrowed during close".to_owned())?;
            state.close()
        })?;

        Ok(Self {
            state,
            filesystem_root: observed_root,
        })
    }

    #[must_use]
    pub fn installation(&self) -> InstalledAdapterReport {
        InstalledAdapterReport::observed(
            ScenarioAdapter::AssetServer,
            self.filesystem_root.clone(),
            InstalledAdapterReport::SHARED_SCENARIO_WORKSPACE,
            InstalledClockControl::None,
            InstalledRandomnessControl::None,
        )
    }

    pub fn server(&self) -> Result<Ref<'_, AssetServer>, String> {
        let state = self
            .state
            .try_borrow()
            .map_err(|_| "scenario asset server is mutably borrowed".to_owned())?;
        if state.server.is_none() {
            return Err("scenario asset server is closed".to_owned());
        }
        Ok(Ref::map(state, |state| {
            state
                .server
                .as_ref()
                .expect("asset server presence was checked before mapping")
        }))
    }

    pub fn server_mut(&self) -> Result<RefMut<'_, AssetServer>, String> {
        let state = self
            .state
            .try_borrow_mut()
            .map_err(|_| "scenario asset server is already borrowed".to_owned())?;
        if state.server.is_none() {
            return Err("scenario asset server is closed".to_owned());
        }
        Ok(RefMut::map(state, |state| {
            state
                .server
                .as_mut()
                .expect("asset server presence was checked before mapping")
        }))
    }
}

impl ScenarioScope {
    pub fn install_asset_server(&mut self) -> Result<(), String> {
        let declared = self
            .plan
            .as_ref()
            .ok_or_else(|| "asset-server installation requires a scenario plan".to_owned())?
            .metadata()
            .adapters
            .clone();
        if !declared.contains(&ScenarioAdapter::AssetServer) {
            return Err(self.installed_adapters.reject(
                "adapter `asset-server` was installed but is not declared by the reviewed scenario",
            ));
        }
        if self.asset_server.is_some() {
            return Err(self
                .installed_adapters
                .reject("adapter `asset-server` was installed more than once"));
        }
        let Some((filesystem_root, _)) = self.workspace_paths() else {
            return Err(self
                .installed_adapters
                .reject("asset-server installation requires an installed scenario workspace"));
        };
        let filesystem_root = filesystem_root.to_owned();
        let adapter =
            match AssetServerAdapter::install(&filesystem_root, &mut self.cleanup_resources) {
                Ok(adapter) => adapter,
                Err(error) => {
                    let error = format!("install adapter `asset-server`: {error}");
                    self.installed_adapters.reject(error.clone());
                    return Err(error);
                }
            };
        self.installed_adapters
            .record(&declared, ScenarioAdapter::AssetServer)?;
        self.asset_server = Some(adapter);
        Ok(())
    }

    pub fn asset_server(&self) -> Result<&AssetServerAdapter, String> {
        self.asset_server
            .as_ref()
            .ok_or_else(|| "asset-server adapter is not installed".to_owned())
    }
}

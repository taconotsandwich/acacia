use super::CargoProcessAdapter;
use crate::{ScenarioAdapter, scenario::ScenarioScope};

impl ScenarioScope {
    pub fn install_cargo_process(&mut self) -> Result<(), String> {
        let (declared, clock, randomness, decision) = {
            let plan = self
                .plan
                .as_ref()
                .ok_or_else(|| "cargo-process installation requires a scenario plan".to_owned())?;
            (
                plan.metadata().adapters.clone(),
                plan.metadata().clock,
                plan.metadata().randomness,
                plan.capability_decision().clone(),
            )
        };
        if !declared.contains(&ScenarioAdapter::CargoProcess) {
            return Err(self
                .installed_adapters
                .reject("adapter `cargo-process` was installed but is not declared by the reviewed scenario"));
        }
        if self.cargo_process.is_some() {
            return Err(self
                .installed_adapters
                .reject("adapter `cargo-process` was installed more than once"));
        }
        let Some((filesystem_root, scenario_root)) = self.workspace_paths() else {
            return Err(self
                .installed_adapters
                .reject("cargo-process installation requires an installed scenario workspace"));
        };
        let filesystem_root = filesystem_root.to_owned();
        let scenario_root = scenario_root.to_owned();
        let adapter = match CargoProcessAdapter::install(
            clock,
            randomness,
            &filesystem_root,
            &scenario_root,
            &decision,
            &mut self.cleanup_resources,
        ) {
            Ok(adapter) => adapter,
            Err(error) => {
                let error = format!("install adapter `cargo-process`: {error}");
                self.installed_adapters.reject(error.clone());
                return Err(error);
            }
        };
        self.installed_adapters
            .record(&declared, ScenarioAdapter::CargoProcess)?;
        self.cargo_process = Some(adapter);
        Ok(())
    }

    pub fn cargo_process(&self) -> Result<&CargoProcessAdapter, String> {
        self.cargo_process
            .as_ref()
            .ok_or_else(|| "cargo-process adapter is not installed".to_owned())
    }
}

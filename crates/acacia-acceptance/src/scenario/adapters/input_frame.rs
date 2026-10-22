use std::{
    cell::{Ref, RefCell, RefMut},
    fmt,
    path::{Path, PathBuf},
    rc::Rc,
};

use acacia_input::{config::InputConfig, InputResource};

use super::{
    fixed_timestep_seconds, InstalledAdapterReport, InstalledClockControl,
    InstalledRandomnessControl, ScenarioAdapterResources,
};
use crate::{scenario::ScenarioScope, ClockControl, RandomnessControl, ScenarioAdapter};

const RESOURCE_NAME: &str = "input-frame";

struct InputFrameState {
    resource: Option<InputResource>,
    closed: bool,
}

impl InputFrameState {
    fn close(&mut self) -> Result<(), String> {
        if self.closed {
            return Err("scenario input-frame adapter was already closed".to_owned());
        }
        self.resource = None;
        self.closed = true;
        Ok(())
    }
}

pub struct InputFrameAdapter {
    state: Rc<RefCell<InputFrameState>>,
    filesystem_root: PathBuf,
    fixed_seconds: f32,
}

impl fmt::Debug for InputFrameAdapter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (open, configured) = self.state.try_borrow().map_or((false, false), |state| {
            (!state.closed, state.resource.is_some())
        });
        formatter
            .debug_struct("InputFrameAdapter")
            .field("filesystem_root", &self.filesystem_root)
            .field("fixed_seconds_bits", &self.fixed_seconds.to_bits())
            .field("open", &open)
            .field("configured", &configured)
            .finish()
    }
}

impl InputFrameAdapter {
    pub(in crate::scenario) fn install(
        clock: ClockControl,
        randomness: RandomnessControl,
        filesystem_root: &Path,
        scenario_root: &Path,
        resources: &mut ScenarioAdapterResources,
    ) -> Result<Self, String> {
        if !filesystem_root.is_dir() {
            return Err(format!(
                "input-frame filesystem root {} is not an installed scenario directory",
                filesystem_root.display()
            ));
        }
        if !scenario_root.is_dir() || !filesystem_root.starts_with(scenario_root) {
            return Err(format!(
                "input-frame scenario root {} does not own workspace root {}",
                scenario_root.display(),
                filesystem_root.display()
            ));
        }
        if randomness != RandomnessControl::None {
            return Err("input-frame has no random-seed consumer or readback".to_owned());
        }
        let ClockControl::Fixed(timestep) = clock else {
            return Err("input-frame requires a reviewed fixed timestep".to_owned());
        };
        let fixed_seconds = fixed_timestep_seconds(timestep)?;
        let state = Rc::new(RefCell::new(InputFrameState {
            resource: None,
            closed: false,
        }));
        let close_state = Rc::clone(&state);
        resources.register(RESOURCE_NAME, move || {
            let mut state = close_state
                .try_borrow_mut()
                .map_err(|_| "scenario input resource is still borrowed during close".to_owned())?;
            state.close()
        })?;
        Ok(Self {
            state,
            filesystem_root: filesystem_root.to_owned(),
            fixed_seconds,
        })
    }

    #[must_use]
    pub fn installation(&self) -> InstalledAdapterReport {
        InstalledAdapterReport::observed(
            ScenarioAdapter::InputFrame,
            self.filesystem_root.clone(),
            InstalledAdapterReport::SHARED_SCENARIO_WORKSPACE,
            InstalledClockControl::FixedSeconds {
                seconds_bits: self.fixed_seconds.to_bits(),
            },
            InstalledRandomnessControl::None,
        )
    }

    pub fn configure_from_toml(&self, source: &str) -> Result<(), String> {
        let config = InputConfig::from_asset_toml(source)
            .map_err(|error| format!("parse reviewed input configuration: {error}"))?;
        let mut resource = InputResource::new();
        let prepared = resource
            .prepare_asset_maps("reviewed-input", &config)
            .map_err(|error| format!("build reviewed input asset: {error}"))?;
        resource.apply_prepared_asset_maps(prepared);
        let mut state = self
            .state
            .try_borrow_mut()
            .map_err(|_| "scenario input resource is already borrowed".to_owned())?;
        if state.closed {
            return Err("scenario input-frame adapter is closed".to_owned());
        }
        if state.resource.is_some() {
            return Err("scenario input-frame adapter was configured more than once".to_owned());
        }
        state.resource = Some(resource);
        Ok(())
    }

    pub fn delta_seconds(&self) -> f64 {
        f64::from(self.fixed_seconds)
    }

    pub fn resource(&self) -> Result<Ref<'_, InputResource>, String> {
        let state = self
            .state
            .try_borrow()
            .map_err(|_| "scenario input resource is mutably borrowed".to_owned())?;
        if state.closed {
            return Err("scenario input-frame adapter is closed".to_owned());
        }
        if state.resource.is_none() {
            return Err("scenario input-frame adapter is not configured".to_owned());
        }
        Ok(Ref::map(state, |state| {
            state
                .resource
                .as_ref()
                .expect("input resource presence was checked before mapping")
        }))
    }

    pub fn resource_mut(&self) -> Result<RefMut<'_, InputResource>, String> {
        let state = self
            .state
            .try_borrow_mut()
            .map_err(|_| "scenario input resource is already borrowed".to_owned())?;
        if state.closed {
            return Err("scenario input-frame adapter is closed".to_owned());
        }
        if state.resource.is_none() {
            return Err("scenario input-frame adapter is not configured".to_owned());
        }
        Ok(RefMut::map(state, |state| {
            state
                .resource
                .as_mut()
                .expect("input resource presence was checked before mapping")
        }))
    }
}

impl ScenarioScope {
    pub fn install_input_frame(&mut self) -> Result<(), String> {
        let (declared, clock, randomness) = {
            let metadata = self
                .plan
                .as_ref()
                .ok_or_else(|| "input-frame installation requires a scenario plan".to_owned())?
                .metadata();
            (
                metadata.adapters.clone(),
                metadata.clock,
                metadata.randomness,
            )
        };
        if !declared.contains(&ScenarioAdapter::InputFrame) {
            return Err(self.installed_adapters.reject(
                "adapter `input-frame` was installed but is not declared by the reviewed scenario",
            ));
        }
        if self.input_frame.is_some() {
            return Err(self
                .installed_adapters
                .reject("adapter `input-frame` was installed more than once"));
        }
        let Some((filesystem_root, scenario_root)) = self.workspace_paths() else {
            return Err(self
                .installed_adapters
                .reject("input-frame installation requires an installed scenario workspace"));
        };
        let filesystem_root = filesystem_root.to_owned();
        let scenario_root = scenario_root.to_owned();
        let adapter = match InputFrameAdapter::install(
            clock,
            randomness,
            &filesystem_root,
            &scenario_root,
            &mut self.cleanup_resources,
        ) {
            Ok(adapter) => adapter,
            Err(error) => {
                let error = format!("install adapter `input-frame`: {error}");
                self.installed_adapters.reject(error.clone());
                return Err(error);
            }
        };
        self.installed_adapters
            .record(&declared, ScenarioAdapter::InputFrame)?;
        self.input_frame = Some(adapter);
        Ok(())
    }

    pub fn input_frame(&self) -> Result<&InputFrameAdapter, String> {
        self.input_frame
            .as_ref()
            .ok_or_else(|| "input-frame adapter is not installed".to_owned())
    }
}

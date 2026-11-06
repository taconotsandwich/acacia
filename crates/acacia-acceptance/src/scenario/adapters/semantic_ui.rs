mod canvas;

use std::{
    cell::{Ref, RefCell, RefMut},
    fmt,
    path::{Path, PathBuf},
    rc::Rc,
};

pub use canvas::HeadlessCanvas;

use super::{
    InstalledAdapterReport, InstalledClockControl, InstalledRandomnessControl,
    ScenarioAdapterResources,
};
use crate::{ClockControl, RandomnessControl, ScenarioAdapter, scenario::ScenarioScope};

const RESOURCE_NAME: &str = "semantic-ui";

struct SemanticUiState {
    canvas: Option<HeadlessCanvas>,
    closed: bool,
}

impl SemanticUiState {
    fn close(&mut self) -> Result<(), String> {
        if self.closed {
            return Err("scenario semantic-ui adapter was already closed".to_owned());
        }
        self.canvas = None;
        self.closed = true;
        Ok(())
    }
}

pub struct SemanticUiAdapter {
    state: Rc<RefCell<SemanticUiState>>,
    filesystem_root: PathBuf,
}

impl fmt::Debug for SemanticUiAdapter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (open, mounted) = self.state.try_borrow().map_or((false, false), |state| {
            (!state.closed, state.canvas.is_some())
        });
        formatter
            .debug_struct("SemanticUiAdapter")
            .field("filesystem_root", &self.filesystem_root)
            .field("open", &open)
            .field("mounted", &mounted)
            .finish()
    }
}

impl SemanticUiAdapter {
    pub(in crate::scenario) fn install(
        clock: ClockControl,
        randomness: RandomnessControl,
        filesystem_root: &Path,
        scenario_root: &Path,
        resources: &mut ScenarioAdapterResources,
    ) -> Result<Self, String> {
        if !filesystem_root.is_dir() {
            return Err(format!(
                "semantic-ui filesystem root {} is not an installed scenario directory",
                filesystem_root.display()
            ));
        }
        if !scenario_root.is_dir() || !filesystem_root.starts_with(scenario_root) {
            return Err(format!(
                "semantic-ui scenario root {} does not own workspace root {}",
                scenario_root.display(),
                filesystem_root.display()
            ));
        }
        if clock != ClockControl::None {
            return Err("semantic-ui has no clock consumer or readback".to_owned());
        }
        if randomness != RandomnessControl::None {
            return Err("semantic-ui has no random-seed consumer or readback".to_owned());
        }
        let state = Rc::new(RefCell::new(SemanticUiState {
            canvas: None,
            closed: false,
        }));
        let close_state = Rc::clone(&state);
        resources.register(RESOURCE_NAME, move || {
            let mut state = close_state.try_borrow_mut().map_err(|_| {
                "scenario semantic UI canvas is still borrowed during close".to_owned()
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
            ScenarioAdapter::SemanticUi,
            self.filesystem_root.clone(),
            InstalledAdapterReport::SHARED_SCENARIO_WORKSPACE,
            InstalledClockControl::None,
            InstalledRandomnessControl::None,
        )
    }

    pub fn mount_document(&self, html: &str, width: u32, height: u32) -> Result<(), String> {
        if width == 0 || height == 0 {
            return Err("semantic-ui canvas dimensions must be non-zero".to_owned());
        }
        let canvas = HeadlessCanvas::new(html, width, height);
        let mut state = self
            .state
            .try_borrow_mut()
            .map_err(|_| "scenario semantic UI canvas is already borrowed".to_owned())?;
        if state.closed {
            return Err("scenario semantic-ui adapter is closed".to_owned());
        }
        if state.canvas.is_some() {
            return Err("scenario semantic-ui adapter mounted more than one document".to_owned());
        }
        state.canvas = Some(canvas);
        Ok(())
    }

    pub fn canvas(&self) -> Result<Ref<'_, HeadlessCanvas>, String> {
        let state = self
            .state
            .try_borrow()
            .map_err(|_| "scenario semantic UI canvas is mutably borrowed".to_owned())?;
        if state.closed {
            return Err("scenario semantic-ui adapter is closed".to_owned());
        }
        if state.canvas.is_none() {
            return Err("scenario semantic-ui adapter has no mounted document".to_owned());
        }
        Ok(Ref::map(state, |state| {
            state
                .canvas
                .as_ref()
                .expect("canvas presence was checked before mapping")
        }))
    }

    pub fn canvas_mut(&self) -> Result<RefMut<'_, HeadlessCanvas>, String> {
        let state = self
            .state
            .try_borrow_mut()
            .map_err(|_| "scenario semantic UI canvas is already borrowed".to_owned())?;
        if state.closed {
            return Err("scenario semantic-ui adapter is closed".to_owned());
        }
        if state.canvas.is_none() {
            return Err("scenario semantic-ui adapter has no mounted document".to_owned());
        }
        Ok(RefMut::map(state, |state| {
            state
                .canvas
                .as_mut()
                .expect("canvas presence was checked before mapping")
        }))
    }
}

impl ScenarioScope {
    pub fn install_semantic_ui(&mut self) -> Result<(), String> {
        let (declared, clock, randomness) = {
            let metadata = self
                .plan
                .as_ref()
                .ok_or_else(|| "semantic-ui installation requires a scenario plan".to_owned())?
                .metadata();
            (
                metadata.adapters.clone(),
                metadata.clock,
                metadata.randomness,
            )
        };
        if !declared.contains(&ScenarioAdapter::SemanticUi) {
            return Err(self.installed_adapters.reject(
                "adapter `semantic-ui` was installed but is not declared by the reviewed scenario",
            ));
        }
        if self.semantic_ui.is_some() {
            return Err(self
                .installed_adapters
                .reject("adapter `semantic-ui` was installed more than once"));
        }
        let Some((filesystem_root, scenario_root)) = self.workspace_paths() else {
            return Err(self
                .installed_adapters
                .reject("semantic-ui installation requires an installed scenario workspace"));
        };
        let filesystem_root = filesystem_root.to_owned();
        let scenario_root = scenario_root.to_owned();
        let adapter = match SemanticUiAdapter::install(
            clock,
            randomness,
            &filesystem_root,
            &scenario_root,
            &mut self.cleanup_resources,
        ) {
            Ok(adapter) => adapter,
            Err(error) => {
                let error = format!("install adapter `semantic-ui`: {error}");
                self.installed_adapters.reject(error.clone());
                return Err(error);
            }
        };
        self.installed_adapters
            .record(&declared, ScenarioAdapter::SemanticUi)?;
        self.semantic_ui = Some(adapter);
        Ok(())
    }

    pub fn semantic_ui(&self) -> Result<&SemanticUiAdapter, String> {
        self.semantic_ui
            .as_ref()
            .ok_or_else(|| "semantic-ui adapter is not installed".to_owned())
    }
}

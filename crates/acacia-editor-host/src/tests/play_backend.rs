use acacia_editor::play::{PlayError, PlayViewport};
use acacia_editor::session::EditorSession;
use acacia_node::NodeFile;

#[derive(Debug, Default)]
pub(crate) struct Backend {
    pub(crate) world: Option<NodeFile>,
    /// What the running game reports in place of the world it entered with.
    pub(crate) live: Option<NodeFile>,
    pub(crate) fail_step: bool,
    pub(crate) steps: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    pub(crate) fail_enter: bool,
    pub(crate) fail_exit: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Every viewport the session sent, oldest first.
    pub(crate) viewports: std::sync::Arc<std::sync::Mutex<Vec<PlayViewport>>>,
    /// How many times the session asked for the running world.
    pub(crate) snapshots: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    /// Every input the session sent, oldest first.
    pub(crate) inputs: std::sync::Arc<std::sync::Mutex<Vec<acacia_editor::play::PlayInput>>>,
    pub(crate) reloads: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    pub(crate) without_managed_scripts: bool,
    pub(crate) script_image: Option<std::path::PathBuf>,
    pub(crate) entered_images: std::sync::Arc<std::sync::Mutex<Vec<Vec<u8>>>>,
}

impl acacia_editor::play::PlayModeBackend for Backend {
    fn set_viewport(&mut self, viewport: PlayViewport) -> Result<(), PlayError> {
        self.viewports.lock().unwrap().push(viewport);
        Ok(())
    }
    fn enter(
        &mut self,
        world: &NodeFile,
        _root: &std::path::Path,
    ) -> Result<acacia_editor::play::PlayStepResult, PlayError> {
        if let Some(path) = &self.script_image {
            self.entered_images
                .lock()
                .unwrap()
                .push(std::fs::read(path).map_err(|error| PlayError::backend(error.to_string()))?);
        }
        self.world = Some(world.clone());
        if self.fail_enter {
            return Err(PlayError::backend("entry callback failed"));
        }
        Ok(acacia_editor::play::PlayStepResult {
            frame: 0,
            logs: Vec::new(),
        })
    }
    fn step(&mut self, frames: u32) -> Result<acacia_editor::play::PlayStepResult, PlayError> {
        if self.fail_step {
            self.world = None;
            return Err(PlayError::backend("step callback failed"));
        }
        self.steps
            .fetch_add(frames as usize, std::sync::atomic::Ordering::SeqCst);
        Ok(acacia_editor::play::PlayStepResult {
            frame: u64::from(frames),
            logs: Vec::new(),
        })
    }
    fn exit(&mut self) -> Result<(), PlayError> {
        if self.fail_exit.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(PlayError::backend("exit callback failed"));
        }
        self.world = None;
        Ok(())
    }
    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        self.snapshots
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let world = self.world.as_ref().ok_or(PlayError::NotActive)?;
        Ok(self.live.as_ref().unwrap_or(world).clone())
    }
    fn is_active(&self) -> bool {
        self.world.is_some()
    }
    fn scripts_loaded(&self) -> bool {
        !self.without_managed_scripts
    }
    fn send_input(&mut self, input: acacia_editor::play::PlayInput) -> Result<(), PlayError> {
        self.inputs.lock().unwrap().push(input);
        Ok(())
    }
    fn reload_scripts(
        &mut self,
        _root: &std::path::Path,
    ) -> Result<acacia_editor::play::ScriptReloadResult, PlayError> {
        self.reloads
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(acacia_editor::play::ScriptReloadResult {
            mode: acacia_editor::play::ScriptReloadMode::Patch,
            message: "Reloaded scripts".into(),
        })
    }
}

pub(crate) fn session(
    backend: impl acacia_editor::play::PlayModeBackend + Send + 'static,
) -> EditorSession {
    let mut state = acacia_editor::state::EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    let mut session = EditorSession::from_state(state);
    session.install_play_backend(backend).unwrap();
    session
}

/// Gamepads a test holds in its hand: what they do is what the test queued.
/// A clone is the same pads; the one the editor reads sees the devices as
/// they were when it last polled, as a platform provider does.
#[cfg(feature = "editor-package-acacia-input")]
#[derive(Clone, Default)]
pub(crate) struct Pad {
    state: std::sync::Arc<std::sync::Mutex<PadState>>,
    polled: Vec<acacia_input::provider::DeviceInfo>,
}

#[cfg(feature = "editor-package-acacia-input")]
#[derive(Default)]
pub(crate) struct PadState {
    events: Vec<acacia_input::QueuedInputEvent>,
    devices: Vec<acacia_input::provider::DeviceInfo>,
}

#[cfg(feature = "editor-package-acacia-input")]
impl Pad {
    /// The pad numbered `pad` is connected.
    pub(crate) fn connect(&self, pad: u32) {
        self.state
            .lock()
            .unwrap()
            .devices
            .push(acacia_input::provider::DeviceInfo {
                id: acacia_input::DeviceId(pad),
                layout: "Gamepad".into(),
                name: format!("Pad {pad}"),
                platform_user: None,
                controls: Vec::new(),
            });
    }

    pub(crate) fn disconnect(&self, pad: u32) {
        self.state
            .lock()
            .unwrap()
            .devices
            .retain(|device| device.id.0 != pad);
    }

    pub(crate) fn button(&self, pad: u32, button: &str, pressed: bool) {
        self.push(pad, button, acacia_input::ActionValue::Bool(pressed));
    }

    pub(crate) fn axis(&self, pad: u32, axis: &str, value: f32) {
        self.push(pad, axis, acacia_input::ActionValue::Axis(value));
    }

    fn push(&self, pad: u32, control: &str, value: acacia_input::ActionValue) {
        self.state
            .lock()
            .unwrap()
            .events
            .push(acacia_input::QueuedInputEvent {
                device_id: acacia_input::DeviceId(pad),
                control_path: format!("Gamepad/{control}").into(),
                value,
            });
    }
}

#[cfg(feature = "editor-package-acacia-input")]
impl acacia_input::InputProvider for Pad {
    fn poll(
        &mut self,
        events: &mut Vec<acacia_input::RawInputEvent>,
        _text: &mut Vec<acacia_input::raw::TextInputEvent>,
        controls: &mut acacia_input::ControlPathInterner,
    ) {
        let mut state = self.state.lock().unwrap();
        events.extend(state.events.drain(..).map(|event| event.intern(controls)));
        self.polled.clone_from(&state.devices);
    }

    fn devices(&self) -> &[acacia_input::provider::DeviceInfo] {
        &self.polled
    }

    fn set_haptics(&mut self, _device: acacia_input::DeviceId, _low: f32, _high: f32, _secs: f32) {}

    fn stop_haptics(&mut self, _device: acacia_input::DeviceId) {}
}

/// The gamepad inputs `inputs` recorded, in order.
#[cfg(feature = "editor-package-acacia-input")]
pub(crate) fn gamepad_inputs(
    inputs: &std::sync::Mutex<Vec<acacia_editor::play::PlayInput>>,
) -> Vec<(u32, String, acacia_editor::play::PlayGamepadValue)> {
    inputs
        .lock()
        .unwrap()
        .iter()
        .filter_map(|input| match input {
            acacia_editor::play::PlayInput::Gamepad {
                pad,
                control,
                value,
            } => Some((*pad, control.clone(), *value)),
            _ => None,
        })
        .collect()
}

use std::collections::VecDeque;
use std::fmt;

use crate::hash::{HashMap, HashSet};

use acacia_app::{App, Plugin};
use acacia_ecs::{Event, Phase, Resource};

use crate::accessibility::{AccessibilityConfig, AccessibilityState};
use crate::config::InputConfig;
use crate::context::ContextStack;
use crate::control_path::{ActionId, ControlId, ControlPathInterner, DeviceId};
use crate::intent_log::IntentLog;
use crate::interaction::{Interaction, InteractionDescriptor};
use crate::mapping::{resolve_bindings_for_map_names, ActionMapSet};
use crate::provider::{InputProvider, InputProviderRegistry, PendingInputProviders, RawInputEvent};
use crate::raw::RawDeviceState;
use crate::rebind::RebindState;
use crate::snapshot::{capture, inject, FrameInput};
use crate::types::{ActionPhase, ActionValue, ActionValueType};

// ---------------------------------------------------------------------------
// Events
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct DeviceConnectedEvent {
    pub device_type: String,
    pub device_name: String,
}
impl Event for DeviceConnectedEvent {}

#[derive(Debug, Clone)]
pub struct DeviceDisconnectedEvent {
    pub device_type: String,
    pub device_name: String,
}
impl Event for DeviceDisconnectedEvent {}

#[derive(Debug, Clone)]
pub struct SchemeChangedEvent {
    pub old_scheme: Option<String>,
    pub new_scheme: String,
}
impl Event for SchemeChangedEvent {}

#[derive(Debug, Clone)]
pub struct ActionEvent {
    pub action_id: ActionId,
    pub phase: ActionPhase,
    pub value: ActionValue,
    pub timestamp: f64,
    pub frame: u64,
}
impl Event for ActionEvent {}

// ---------------------------------------------------------------------------
// InputResource
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputValueLocation {
    RawEvent { control_path: String },
    InjectedAction { action_id: ActionId },
}

impl fmt::Display for InputValueLocation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RawEvent { control_path } => write!(formatter, "raw control `{control_path}`"),
            Self::InjectedAction { action_id } => {
                write!(formatter, "injected action {}", action_id.0)
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InputPollError {
    #[error("typed malformed-input error for unregistered custom value type {type_id}")]
    UnregisteredCustomValue {
        location: InputValueLocation,
        type_id: u64,
    },
    #[error("typed malformed-input error for {value_type} schema-hash mismatch")]
    CustomValueSchemaHashMismatch {
        location: InputValueLocation,
        value_type: String,
        type_id: u64,
        expected: u64,
        actual: u64,
    },
    #[error("typed malformed-input error for {value_type} payload-size mismatch")]
    CustomValuePayloadSizeMismatch {
        location: InputValueLocation,
        value_type: String,
        type_id: u64,
        expected: usize,
        actual: usize,
    },
    #[error("typed malformed-input error for injected action {} value-type mismatch", action_id.0)]
    InjectedActionValueTypeMismatch {
        action_id: ActionId,
        expected: ActionValueType,
        actual: ActionValueType,
    },
}

/// Capacity of the rolling frame snapshot history buffer.
const SNAPSHOT_HISTORY_CAPACITY: usize = 60;

pub struct InputResource {
    pub interner: ControlPathInterner,
    pub intent_log: IntentLog,
    pub raw_state: RawDeviceState,
    pub action_maps: ActionMapSet,
    pub context_stack: ContextStack,
    pub accessibility: AccessibilityState,
    pub rebind: RebindState,
    pub providers: InputProviderRegistry,
    pub frame: u64,
    pub time: f64,
    pub tick_rate: f64,
    pub prev_values: HashMap<ActionId, ActionValue>,
    pub injected_frame: Option<FrameInput>,
    /// Rolling history of the last `SNAPSHOT_HISTORY_CAPACITY` frame snapshots.
    /// The most recent snapshot is at the back.
    pub snapshot_history: VecDeque<FrameInput>,
    /// The currently active input scheme, e.g. "keyboard_mouse" or "gamepad".
    /// Updated automatically when `input_poll` detects a dominant device type.
    pub active_scheme: Option<String>,
    /// Pending scheme change events to be read by callers after each poll.
    pub pending_scheme_changes: Vec<SchemeChangedEvent>,
    /// Pending action events emitted during the current frame's binding resolution.
    pub pending_action_events: Vec<ActionEvent>,
    pub known_device_ids: HashSet<DeviceId>,
    pub pending_device_connected: Vec<DeviceConnectedEvent>,
    pub pending_device_disconnected: Vec<DeviceDisconnectedEvent>,
    pub last_rebind_status: Option<crate::rebind::RebindStatus>,
    pub simulate_touch: bool,
    pub interaction_states: HashMap<ActionId, (InteractionDescriptor, Box<dyn Interaction>)>,
    scratch: InputScratch,
}

pub(crate) struct PreparedInputConfig {
    interner: ControlPathInterner,
    action_maps: ActionMapSet,
    accessibility_config: AccessibilityConfig,
    log_capacity: usize,
}

impl Resource for InputResource {}

#[derive(Default)]
struct InputScratch {
    events: Vec<RawInputEvent>,
    synthetic_events: Vec<RawInputEvent>,
    current_device_ids: HashSet<DeviceId>,
    active_maps_owned: Vec<String>,
    active_action_ids: Vec<ActionId>,
    consume_all_action_ids: Vec<ActionId>,
    drive_desired_control_ids: Vec<ControlId>,
    drive_release_control_ids: Vec<ControlId>,
}

impl InputResource {
    pub fn new() -> Self {
        Self {
            interner: ControlPathInterner::new(),
            intent_log: IntentLog::new(120),
            raw_state: RawDeviceState::new(),
            action_maps: ActionMapSet::new(),
            context_stack: ContextStack::new(),
            accessibility: AccessibilityState::new(AccessibilityConfig::default()),
            rebind: RebindState::new(),
            providers: InputProviderRegistry::new(),
            frame: 0,
            time: 0.0,
            tick_rate: 1.0 / 60.0,
            prev_values: HashMap::default(),
            injected_frame: None,
            snapshot_history: VecDeque::with_capacity(SNAPSHOT_HISTORY_CAPACITY),
            active_scheme: None,
            pending_scheme_changes: Vec::new(),
            pending_action_events: Vec::new(),
            known_device_ids: HashSet::default(),
            pending_device_connected: Vec::new(),
            pending_device_disconnected: Vec::new(),
            last_rebind_status: None,
            simulate_touch: false,
            interaction_states: HashMap::default(),
            scratch: InputScratch::default(),
        }
    }

    pub fn with_config(config: &InputConfig) -> Result<Self, crate::config::InputConfigError> {
        let mut interner = ControlPathInterner::new();
        let (action_maps, accessibility_config, log_capacity) = config.build(&mut interner)?;
        Ok(Self {
            interner,
            intent_log: IntentLog::new(log_capacity),
            raw_state: RawDeviceState::new(),
            action_maps,
            context_stack: ContextStack::new(),
            accessibility: AccessibilityState::new(accessibility_config),
            rebind: RebindState::new(),
            providers: InputProviderRegistry::new(),
            frame: 0,
            time: 0.0,
            tick_rate: 1.0 / 60.0,
            prev_values: HashMap::default(),
            injected_frame: None,
            snapshot_history: VecDeque::with_capacity(SNAPSHOT_HISTORY_CAPACITY),
            active_scheme: None,
            pending_scheme_changes: Vec::new(),
            pending_action_events: Vec::new(),
            known_device_ids: HashSet::default(),
            pending_device_connected: Vec::new(),
            pending_device_disconnected: Vec::new(),
            last_rebind_status: None,
            simulate_touch: config.simulate_touch.unwrap_or(false),
            interaction_states: HashMap::default(),
            scratch: InputScratch::default(),
        })
    }

    /// Merge additional action maps (e.g. from an InputActionMapAsset) into this
    /// resource. The caller must have already called `config.build(&mut self.interner)`
    /// to get the `ActionMapSet` with interned IDs compatible with this resource.
    pub fn merge_maps(&mut self, map_set: ActionMapSet) {
        for (type_id, schema) in map_set.value_schemas {
            self.action_maps.value_schemas.insert(type_id, schema);
        }
        for (name, map) in map_set.maps {
            self.action_maps.maps.insert(name, map);
        }
        for scheme in map_set.schemes {
            if !self
                .action_maps
                .schemes
                .iter()
                .any(|s| s.name == scheme.name)
            {
                self.action_maps.schemes.push(scheme);
            }
        }
        if self.action_maps.active_scheme.is_none() {
            self.action_maps.active_scheme = map_set.active_scheme;
        }
    }

    /// Rebuild action maps, accessibility, and log capacity from an
    /// [`InputConfig`]. Preserves the current provider, frame counter, time,
    /// tick rate, and snapshot history.
    pub fn reload_config(
        &mut self,
        config: &InputConfig,
    ) -> Result<(), crate::config::InputConfigError> {
        let prepared = self.prepare_reload_config(config)?;
        self.apply_prepared_config(prepared);
        Ok(())
    }

    pub(crate) fn prepare_reload_config(
        &self,
        config: &InputConfig,
    ) -> Result<PreparedInputConfig, crate::config::InputConfigError> {
        let mut interner = self.interner.clone();
        let (action_maps, accessibility_config, log_capacity) = config.build(&mut interner)?;
        Ok(PreparedInputConfig {
            interner,
            action_maps,
            accessibility_config,
            log_capacity,
        })
    }

    pub(crate) fn apply_prepared_config(&mut self, prepared: PreparedInputConfig) {
        self.interner = prepared.interner;
        self.action_maps = prepared.action_maps;
        self.accessibility = AccessibilityState::new(prepared.accessibility_config);
        self.intent_log = IntentLog::new(prepared.log_capacity);
        self.prev_values.clear();
    }

    pub fn set_provider(&mut self, provider: Box<dyn InputProvider>) {
        self.providers.replace_with(provider);
    }

    pub fn add_provider(&mut self, provider: Box<dyn InputProvider>) {
        self.providers.add(provider);
    }

    pub fn inject_frame_input(&mut self, frame_input: FrameInput) {
        self.injected_frame = Some(frame_input);
    }

    /// Drive the raw keyboard directly so that, for one frame, exactly `keys`
    /// are held — as if an external device reported them. This lets a headless
    /// host (e.g. the editor's play backend) act as a *virtual keyboard*: a
    /// script reading the normal `Keyboard.Current.IsPressed(..)` API receives
    /// input with no physical device or window, exercising the same code path a
    /// shipping build does (where winit feeds this same `raw_state`).
    ///
    /// `keys` are bare control names — `"Space"`, `"ArrowLeft"`, `"A"` — the same
    /// suffixes the real keyboard provider emits under `"Keyboard/<name>"`, so a
    /// script driven this way behaves identically to one driven by a real device.
    ///
    /// Each call clears the previous frame's press/release edges, then diffs
    /// `keys` against the currently-held set: newly listed keys register a press
    /// (down + held), keys no longer listed register a release (up), and keys
    /// held across both frames stay held with no spurious edge. Unlike
    /// [`inject_frame_input`](Self::inject_frame_input), this writes raw device
    /// state rather than the action intent log, so it needs no action map.
    pub fn drive_keyboard_held<S: AsRef<str>>(&mut self, keys: &[S]) {
        self.raw_state.keyboard.begin_frame();
        self.scratch.drive_desired_control_ids.clear();
        self.scratch.drive_desired_control_ids.extend(
            keys.iter()
                .map(|key| ControlId(self.interner.intern(&format!("Keyboard/{}", key.as_ref())))),
        );
        self.scratch.drive_release_control_ids.clear();
        self.scratch.drive_release_control_ids.extend(
            self.raw_state
                .keyboard
                .held
                .iter()
                .copied()
                .filter(|id| !self.scratch.drive_desired_control_ids.contains(id)),
        );
        for id in self.scratch.drive_release_control_ids.drain(..) {
            self.raw_state.keyboard.release(id);
        }
        for id in self.scratch.drive_desired_control_ids.drain(..) {
            if !self.raw_state.keyboard.held.contains(&id) {
                self.raw_state.keyboard.press(id);
            }
        }
    }

    /// Drive the raw mouse so that, for the next frame, the cursor is at
    /// `position` and exactly `buttons` are held — the pointer counterpart to
    /// [`drive_keyboard_held`](Self::drive_keyboard_held). `buttons` are bare
    /// control names under `Mouse/` (e.g. `"LeftButton"`, `"RightButton"`,
    /// `"MiddleButton"`); an empty slice releases all buttons. State persists
    /// until the next call, so a held button is repeated each frame and released
    /// by omitting it. Writes raw device state directly (no action map needed),
    /// so a script reading `Mouse/Position` / `Mouse/LeftButton` sees it with no
    /// window — the agent (or the editor's play viewport) *is* the pointer.
    pub fn drive_pointer<S: AsRef<str>>(&mut self, position: [f32; 2], buttons: &[S]) {
        let previous = self.raw_state.mouse.position;
        self.raw_state.mouse.begin_frame();
        self.raw_state.mouse.position = position;
        self.raw_state.mouse.delta = [position[0] - previous[0], position[1] - previous[1]];
        self.scratch.drive_desired_control_ids.clear();
        self.scratch.drive_desired_control_ids.extend(
            buttons.iter().map(|button| {
                ControlId(self.interner.intern(&format!("Mouse/{}", button.as_ref())))
            }),
        );
        self.scratch.drive_release_control_ids.clear();
        self.scratch.drive_release_control_ids.extend(
            self.raw_state
                .mouse
                .held
                .iter()
                .copied()
                .filter(|id| !self.scratch.drive_desired_control_ids.contains(id)),
        );
        for id in self.scratch.drive_release_control_ids.drain(..) {
            self.raw_state.mouse.release(id);
        }
        for id in self.scratch.drive_desired_control_ids.drain(..) {
            if !self.raw_state.mouse.held.contains(&id) {
                self.raw_state.mouse.press(id);
            }
        }
    }

    /// Returns the most recent frame snapshot, if any.
    pub fn last_snapshot(&self) -> Option<&FrameInput> {
        self.snapshot_history.back()
    }

    fn push_snapshot(&mut self, snapshot: FrameInput) {
        if self.snapshot_history.len() == SNAPSHOT_HISTORY_CAPACITY {
            self.snapshot_history.pop_front();
        }
        self.snapshot_history.push_back(snapshot);
    }
}

impl Default for InputResource {
    fn default() -> Self {
        Self::new()
    }
}

mod event_processing;
mod resource;

pub use event_processing::process_raw_event;
use event_processing::{apply_detected_scheme, detect_scheme};

// ---------------------------------------------------------------------------
// input_poll system
// ---------------------------------------------------------------------------

pub fn input_poll(
    mut input: acacia_ecs::system::param::ResMut<InputResource>,
    mut pending: acacia_ecs::system::param::ResMut<PendingInputProviders>,
) {
    if !pending.0.is_empty() {
        for provider in pending.0.drain(..) {
            input.add_provider(provider);
        }
    }
    if let Err(error) = input.poll_tick() {
        tracing::warn!(?error, "Input poll rejected malformed input");
    }
}

// ---------------------------------------------------------------------------
// InputPlugin
// ---------------------------------------------------------------------------

pub struct InputPlugin;

impl Plugin for InputPlugin {
    fn build(&self, app: &mut App) {
        app.register_settings::<crate::InputSettings>();
        if app.world.get_resource::<PendingInputProviders>().is_none() {
            app.add_resource(PendingInputProviders::default());
        }
        if app.world.get_resource::<InputResource>().is_none() {
            #[allow(unused_mut)]
            let mut resource = InputResource::new();
            #[cfg(feature = "gilrs")]
            {
                match crate::provider_gilrs::GilrsProvider::new() {
                    Ok(provider) => resource.add_provider(Box::new(provider)),
                    Err(e) => tracing::warn!("Failed to initialize gilrs: {e}"),
                }
            }
            app.add_resource(resource);
        }
        if app
            .world
            .get_resource::<crate::cursor::CursorState>()
            .is_none()
        {
            app.add_resource(crate::cursor::CursorState::new());
        }
        app.add_event::<DeviceConnectedEvent>();
        app.add_event::<DeviceDisconnectedEvent>();
        app.add_event::<SchemeChangedEvent>();
        app.add_event::<ActionEvent>();
        app.add_system(Phase::EarlyUpdate, input_poll);
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/plugin/mod.rs"]
mod tests;

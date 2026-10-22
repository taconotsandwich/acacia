#[cfg(feature = "action-maps")]
use std::collections::VecDeque;
use std::fmt;

use crate::hash::HashMap;

use acacia_app::{App, Plugin};
use acacia_ecs::{Event, Phase, Resource};

#[cfg(feature = "action-maps")]
use crate::accessibility::{AccessibilityConfig, AccessibilityState};
#[cfg(feature = "action-maps")]
use crate::config::InputConfig;
#[cfg(feature = "action-maps")]
use crate::context::ContextStack;
use crate::control_path::{ActionId, ControlId, ControlPathInterner, DeviceId};
#[cfg(feature = "action-maps")]
use crate::intent_log::IntentLog;
#[cfg(feature = "action-maps")]
use crate::interaction::{Interaction, InteractionDescriptor};
#[cfg(feature = "action-maps")]
use crate::mapping::{
    cancel_inactive_bindings, context_maps, resolve_bindings_for_maps, ActionMapSet, MapResolution,
};
use crate::provider::{InputProvider, InputProviderRegistry, PendingInputProviders, RawInputEvent};
use crate::raw::RawDeviceState;
#[cfg(feature = "action-maps")]
use crate::rebind::RebindState;
#[cfg(feature = "action-maps")]
use crate::snapshot::{capture, inject, FrameInput};
#[cfg(feature = "action-maps")]
use crate::types::ActionPhase;
use crate::types::{ActionValue, ActionValueType};

// ---------------------------------------------------------------------------
// Events
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct DeviceConnectedEvent {
    pub device_id: DeviceId,
    pub device_type: String,
    pub device_name: String,
}
impl Event for DeviceConnectedEvent {}

#[derive(Debug, Clone)]
pub struct DeviceDisconnectedEvent {
    pub device_id: DeviceId,
    pub device_type: String,
    pub device_name: String,
}
impl Event for DeviceDisconnectedEvent {}

#[cfg(feature = "action-maps")]
#[derive(Debug, Clone)]
pub struct SchemeChangedEvent {
    pub old_scheme: Option<String>,
    pub new_scheme: String,
    pub frame: u64,
}
#[cfg(feature = "action-maps")]
impl Event for SchemeChangedEvent {}

#[cfg(feature = "action-maps")]
#[derive(Debug, Clone)]
pub struct ActionEvent {
    pub action_id: ActionId,
    pub phase: ActionPhase,
    pub value: ActionValue,
    pub timestamp: f64,
    pub frame: u64,
}
#[cfg(feature = "action-maps")]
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
    #[error("typed malformed-input error for a non-finite value at {location}")]
    NonFiniteValue { location: InputValueLocation },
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
#[cfg(feature = "action-maps")]
const SNAPSHOT_HISTORY_CAPACITY: usize = 60;

pub struct KnownDevice {
    pub device_type: &'static str,
    pub name: String,
}

/// Without `action-maps` this keeps only what carries a provider event through
/// to [`RawDeviceState`]: the interner, the raw state itself, the provider
/// registry and the frame clock. Every other field feeds action resolution.
pub struct InputResource {
    pub interner: ControlPathInterner,
    #[cfg(feature = "action-maps")]
    pub intent_log: IntentLog,
    pub raw_state: RawDeviceState,
    #[cfg(feature = "action-maps")]
    pub action_maps: ActionMapSet,
    #[cfg(feature = "action-maps")]
    project_definitions: ActionMapSet,
    #[cfg(feature = "action-maps")]
    project_accessibility: crate::accessibility::AuthoredAccessibility,
    #[cfg(feature = "action-maps")]
    asset_maps: HashMap<String, ActionMapSet>,
    #[cfg(feature = "action-maps")]
    pub context_stack: ContextStack,
    #[cfg(feature = "action-maps")]
    pub accessibility: AccessibilityState,
    #[cfg(feature = "action-maps")]
    pub rebind: RebindState,
    pub providers: InputProviderRegistry,
    pub frame: u64,
    pub time: f64,
    pub frame_delta: f64,
    #[cfg(feature = "action-maps")]
    pub prev_values: HashMap<ActionId, ActionValue>,
    #[cfg(feature = "action-maps")]
    pub injected_frame: Option<FrameInput>,
    /// Rolling history of the last `SNAPSHOT_HISTORY_CAPACITY` frame snapshots.
    /// The most recent snapshot is at the back.
    #[cfg(feature = "action-maps")]
    pub snapshot_history: VecDeque<FrameInput>,
    /// The currently active input scheme, e.g. "keyboard_mouse" or "gamepad".
    /// Updated automatically when `input_poll` detects a dominant device type.
    #[cfg(feature = "action-maps")]
    pub active_scheme: Option<String>,
    #[cfg(feature = "action-maps")]
    scheme_used: bool,
    /// Pending scheme change events to be read by callers after each poll.
    #[cfg(feature = "action-maps")]
    pub pending_scheme_changes: Vec<SchemeChangedEvent>,
    /// Pending action events emitted during the current frame's binding resolution.
    #[cfg(feature = "action-maps")]
    pub pending_action_events: Vec<ActionEvent>,
    pub known_device_ids: HashSet<DeviceId>,
    /// Provider events the last poll rejected, in provider order. Each one was
    /// logged and skipped; the rest of that poll still applied.
    pub rejected_events: Vec<InputPollError>,
    pub pending_device_connected: Vec<DeviceConnectedEvent>,
    pub pending_device_disconnected: Vec<DeviceDisconnectedEvent>,
    #[cfg(feature = "action-maps")]
    pub last_rebind_status: Option<crate::rebind::RebindStatus>,
    /// Only ever set from an input config, so it is unreachable without one.
    #[cfg(feature = "action-maps")]
    pub simulate_touch: bool,
    #[cfg(feature = "action-maps")]
    pub interaction_states: HashMap<ActionId, (InteractionDescriptor, Box<dyn Interaction>)>,
    scratch: InputScratch,
}

#[cfg(feature = "action-maps")]
pub(crate) struct PreparedInputConfig {
    interner: ControlPathInterner,
    project_definitions: ActionMapSet,
    #[cfg(feature = "action-maps")]
    project_accessibility: crate::accessibility::AuthoredAccessibility,
    action_maps: ActionMapSet,
    accessibility_config: AccessibilityConfig,
    log_capacity: usize,
    simulate_touch: bool,
}

impl Resource for InputResource {}

#[derive(Default)]
struct InputScratch {
    events: Vec<RawInputEvent>,
    text_events: Vec<crate::raw::TextInputEvent>,
    #[cfg(feature = "action-maps")]
    synthetic_events: Vec<RawInputEvent>,
    #[cfg(feature = "action-maps")]
    active_maps_owned: Vec<String>,
    #[cfg(feature = "action-maps")]
    active_action_ids: Vec<ActionId>,
    #[cfg(feature = "action-maps")]
    active_maps: Vec<MapResolution>,
    drive_desired_control_ids: Vec<ControlId>,
    drive_release_control_ids: Vec<ControlId>,
}

impl InputResource {
    pub fn new() -> Self {
        Self {
            interner: ControlPathInterner::new(),
            #[cfg(feature = "action-maps")]
            intent_log: IntentLog::new(120),
            raw_state: RawDeviceState::new(),
            #[cfg(feature = "action-maps")]
            action_maps: ActionMapSet::new(),
            #[cfg(feature = "action-maps")]
            project_definitions: ActionMapSet::new(),
            #[cfg(feature = "action-maps")]
            project_accessibility: crate::accessibility::AuthoredAccessibility::default(),
            #[cfg(feature = "action-maps")]
            asset_maps: HashMap::default(),
            #[cfg(feature = "action-maps")]
            context_stack: ContextStack::new(),
            #[cfg(feature = "action-maps")]
            accessibility: AccessibilityState::new(AccessibilityConfig::default()),
            #[cfg(feature = "action-maps")]
            rebind: RebindState::new(),
            providers: InputProviderRegistry::new(),
            frame: 0,
            time: 0.0,
            frame_delta: 0.0,
            #[cfg(feature = "action-maps")]
            prev_values: HashMap::default(),
            #[cfg(feature = "action-maps")]
            injected_frame: None,
            #[cfg(feature = "action-maps")]
            snapshot_history: VecDeque::with_capacity(SNAPSHOT_HISTORY_CAPACITY),
            #[cfg(feature = "action-maps")]
            active_scheme: None,
            #[cfg(feature = "action-maps")]
            scheme_used: false,
            #[cfg(feature = "action-maps")]
            pending_scheme_changes: Vec::new(),
            #[cfg(feature = "action-maps")]
            pending_action_events: Vec::new(),
            known_device_ids: HashSet::default(),
            rejected_events: Vec::new(),
            pending_device_connected: Vec::new(),
            pending_device_disconnected: Vec::new(),
            #[cfg(feature = "action-maps")]
            last_rebind_status: None,
            #[cfg(feature = "action-maps")]
            simulate_touch: false,
            #[cfg(feature = "action-maps")]
            interaction_states: HashMap::default(),
            scratch: InputScratch::default(),
        }
    }

    #[cfg(feature = "action-maps")]
    pub fn with_config(config: &InputConfig) -> Result<Self, crate::config::InputConfigError> {
        if !config.maps.is_empty() {
            return Err(crate::config::InputConfigError::SettingsMaps);
        }
        let mut interner = ControlPathInterner::new();
        let (action_maps, accessibility_config, log_capacity) = config.build(&mut interner)?;
        Ok(Self {
            interner,
            intent_log: IntentLog::new(log_capacity),
            raw_state: RawDeviceState::new(),
            project_definitions: action_maps.clone(),
            project_accessibility: config.authored_accessibility()?,
            action_maps,
            asset_maps: HashMap::default(),
            context_stack: ContextStack::new(),
            accessibility: AccessibilityState::new(accessibility_config),
            rebind: RebindState::new(),
            providers: InputProviderRegistry::new(),
            frame: 0,
            time: 0.0,
            frame_delta: 0.0,
            prev_values: HashMap::default(),
            injected_frame: None,
            snapshot_history: VecDeque::with_capacity(SNAPSHOT_HISTORY_CAPACITY),
            active_scheme: None,
            #[cfg(feature = "action-maps")]
            scheme_used: false,
            pending_scheme_changes: Vec::new(),
            pending_action_events: Vec::new(),
            known_device_ids: HashSet::default(),
            rejected_events: Vec::new(),
            pending_device_connected: Vec::new(),
            pending_device_disconnected: Vec::new(),
            last_rebind_status: None,
            simulate_touch: config.simulate_touch.unwrap_or(false),
            interaction_states: HashMap::default(),
            scratch: InputScratch::default(),
        })
    }

    /// Rebuild action maps, accessibility, and log capacity from an
    /// [`InputConfig`]. Preserves the current provider, frame counter, time,
    /// and raw device state.
    #[cfg(feature = "action-maps")]
    pub fn reload_config(
        &mut self,
        config: &InputConfig,
    ) -> Result<(), crate::config::InputConfigError> {
        let prepared = self.prepare_reload_config(config)?;
        self.apply_prepared_config(prepared);
        Ok(())
    }

    #[cfg(feature = "action-maps")]
    pub(crate) fn prepare_reload_config(
        &self,
        config: &InputConfig,
    ) -> Result<PreparedInputConfig, crate::config::InputConfigError> {
        if !config.maps.is_empty() {
            return Err(crate::config::InputConfigError::SettingsMaps);
        }
        let mut interner = self.interner.clone();
        let (project_definitions, _, log_capacity) = config.build(&mut interner)?;
        let mut action_maps = self.merge_asset_maps(project_definitions.clone(), None)?;
        action_maps.active_scheme.clone_from(&self.active_scheme);
        let project_accessibility = config.authored_accessibility()?;
        let accessibility_config = crate::accessibility::resolve_authored_accessibility(
            &project_accessibility,
            &action_maps,
        );
        Ok(PreparedInputConfig {
            interner,
            project_definitions,
            project_accessibility,
            action_maps,
            accessibility_config,
            log_capacity,
            simulate_touch: config.simulate_touch.unwrap_or(false),
        })
    }

    #[cfg(feature = "action-maps")]
    pub(crate) fn apply_prepared_config(&mut self, prepared: PreparedInputConfig) {
        self.interner = prepared.interner;
        self.project_definitions = prepared.project_definitions;
        self.project_accessibility = prepared.project_accessibility;
        self.action_maps = prepared.action_maps;
        self.accessibility = AccessibilityState::new(prepared.accessibility_config);
        self.intent_log = IntentLog::new(prepared.log_capacity);
        self.prev_values.clear();
        self.interaction_states.clear();
        self.pending_action_events.clear();
        self.snapshot_history.clear();
        self.injected_frame = None;
        self.rebind = RebindState::new();
        self.last_rebind_status = None;
        self.simulate_touch = prepared.simulate_touch;
        let (scheme, _) = detect_scheme(
            &[],
            &self.action_maps,
            self.providers.devices(),
            self.scheme_used,
        );
        apply_detected_scheme(scheme, self);
    }

    pub fn set_provider(&mut self, provider: Box<dyn InputProvider>) {
        self.providers.replace_with(provider);
    }

    pub fn add_provider(&mut self, provider: Box<dyn InputProvider>) {
        self.providers.add(provider);
    }

    #[cfg(feature = "action-maps")]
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
    #[cfg(feature = "action-maps")]
    pub fn last_snapshot(&self) -> Option<&FrameInput> {
        self.snapshot_history.back()
    }

    #[cfg(feature = "action-maps")]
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
#[cfg(feature = "action-maps")]
use event_processing::{apply_detected_scheme, detect_scheme};

// ---------------------------------------------------------------------------
// input_poll system
// ---------------------------------------------------------------------------

pub fn input_poll(
    mut input: acacia_ecs::system::param::ResMut<InputResource>,
    mut pending: acacia_ecs::system::param::ResMut<PendingInputProviders>,
    time: acacia_ecs::system::param::Res<acacia_app::Time>,
) {
    if !pending.0.is_empty() {
        for provider in pending.0.drain(..) {
            input.add_provider(provider);
        }
    }
    if let Err(error) = input.poll_tick(f64::from(time.delta_secs())) {
        tracing::warn!(?error, "Input poll rejected malformed input");
        return;
    }
    if let Some(cursor) = cursor.filter(|cursor| !cursor.dirty) {
        input.raw_state.mouse.locked = cursor.lock_mode != crate::cursor::CursorLockMode::None;
        input.raw_state.mouse.visible = cursor.visible;
    }
}

// ---------------------------------------------------------------------------
// InputPlugin
// ---------------------------------------------------------------------------

pub struct InputPlugin;

struct InputPluginInstalled;

impl Resource for InputPluginInstalled {}

impl Plugin for InputPlugin {
    fn build(&self, app: &mut App) {
        if app.world.get_resource::<InputPluginInstalled>().is_some() {
            return;
        }
        if app.world.get_resource::<PendingInputProviders>().is_none() {
            app.add_resource(PendingInputProviders::default());
        }
        if app.world.get_resource::<InputResource>().is_none() {
            #[allow(unused_mut)]
            let mut resource = InputResource::new();
            #[cfg(all(
                feature = "gilrs",
                any(
                    target_os = "linux",
                    target_os = "macos",
                    target_os = "windows",
                    target_arch = "wasm32"
                )
            ))]
            {
                match crate::provider_gilrs::GilrsProvider::new() {
                    Ok(provider) => resource.add_provider(Box::new(provider)),
                    Err(e) => tracing::warn!("Failed to initialize gilrs: {e}"),
                }
            }
            app.add_resource(resource);
        }
        app.register_settings::<crate::InputSettings>();
        if app
            .world
            .get_resource::<crate::cursor::CursorState>()
            .is_none()
        {
            app.add_resource(crate::cursor::CursorState::new());
        }
        app.add_event::<DeviceConnectedEvent>();
        app.add_event::<DeviceDisconnectedEvent>();
        #[cfg(feature = "action-maps")]
        {
            app.add_event::<SchemeChangedEvent>();
            app.add_event::<ActionEvent>();
        }
        app.schedule
            .add_system_to_set(Phase::EarlyUpdate, "input_poll", input_poll);
        app.schedule
            .configure_set_order(Phase::EarlyUpdate, "input_poll", "script_network_pump");
        app.add_resource(InputPluginInstalled);
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(all(test, feature = "action-maps"))]
#[path = "tests/plugin/mod.rs"]
mod tests;

#[cfg(feature = "action-maps")]
mod assets;
#[cfg(feature = "action-maps")]
pub use assets::PreparedAssetMaps;

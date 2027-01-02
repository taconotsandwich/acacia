use std::fmt;

use crate::hash::HashMap;
use crate::hash::HashSet;

#[cfg(feature = "action-maps")]
use crate::accessibility::AccessibilityConfig;
use crate::devices::PhysicalDevices;
#[cfg(feature = "action-maps")]
use crate::users::UserRegistry;
use acacia_app::{App, Plugin};
#[cfg(feature = "action-maps")]
use acacia_ecs::Event;
use acacia_ecs::system::param::EventWriter;
use acacia_ecs::{Phase, Resource};
use acacia_input_core::window_feed::WINDOW_INPUT_FEED_SET;

/// EarlyUpdate schedule set where `acacia-input` polls and reduces input state.
pub const INPUT_POLL_SET: &str = "input_poll";

#[cfg(feature = "action-maps")]
use crate::config::InputConfig;
use crate::control_path::{ActionId, ControlId, ControlPathInterner, InputDeviceId};
#[cfg(feature = "action-maps")]
use crate::mapping::{ActionMapSet, cancel_inactive_bindings, context_maps, resolve_bindings_for_maps};
use crate::provider::{InputProvider, InputProviderRegistry, PendingInputProviders, RawInputEvent};
use crate::raw::RawDeviceState;
#[cfg(all(test, feature = "action-maps"))]
use crate::snapshot::FrameInput;
#[cfg(feature = "action-maps")]
use crate::snapshot::{capture, inject};
#[cfg(feature = "action-maps")]
use crate::types::ActionPhase;
use crate::types::{InputValue, InputValueKind};

// ---------------------------------------------------------------------------
// Events
// ---------------------------------------------------------------------------

/// A user's control scheme changed.
#[cfg(feature = "action-maps")]
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ControlSchemeChanged {
    pub user: crate::InputUser,
    /// The scheme the user left; `ControlScheme::NONE` when it had none.
    pub previous: crate::mapping::ControlScheme,
    /// The scheme the user plays with now; `ControlScheme::NONE` for none.
    pub current: crate::mapping::ControlScheme,
    /// The input frame the scheme changed in.
    pub frame: u64,
}
#[cfg(feature = "action-maps")]
impl Event for ControlSchemeChanged {}

#[cfg(feature = "action-maps")]
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct InputUnpairedDeviceUse {
    /// The device no user holds.
    pub device: crate::device::InputDevice,
    /// The button pressed on it.
    pub control: crate::device_control::InputControlPath,
}
#[cfg(feature = "action-maps")]
impl Event for InputUnpairedDeviceUse {}

#[cfg(feature = "action-maps")]
#[derive(Debug, Clone)]
pub struct ActionPhaseEvent {
    pub device: Option<InputDeviceId>,
    pub order: u64,
    pub action_id: ActionId,
    pub phase: ActionPhase,
    pub value: InputValue,
    pub timestamp: f64,
    pub frame: u64,
}

// ---------------------------------------------------------------------------
// Input / InputState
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
    UnregisteredCustomValue { location: InputValueLocation, type_id: u64 },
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
        expected: InputValueKind,
        actual: InputValueKind,
    },
}

pub struct KnownDevice {
    pub layout: std::borrow::Cow<'static, str>,
    pub name: String,
    pub platform_user: Option<crate::provider::PlatformUserId>,
    pub resolution: crate::provider::InputResolution,
}

pub struct InputState {
    pub interner: ControlPathInterner,
    pub raw_state: RawDeviceState,
    pub providers: InputProviderRegistry,
    pub frame: u64,
    pub time: f64,
    pub frame_delta: f64,
    pub known_devices: HashMap<InputDeviceId, KnownDevice>,
    pub rejected_events: Vec<InputPollError>,
    /// The devices that went this frame, then those that came.
    pub pending_device_changes: Vec<crate::InputDeviceChange>,
    #[cfg(feature = "action-maps")]
    pub pending_unpaired_device_uses: Vec<InputUnpairedDeviceUse>,
    #[cfg(feature = "action-maps")]
    pending_rebind_finished: Vec<crate::InputRebindFinished>,
    /// First scheme-change frame not yet published to the Rust event queue.
    #[cfg(feature = "action-maps")]
    scheme_event_cursor: u64,
    #[cfg(feature = "action-maps")]
    engine_scheme_cursor: u64,
    published_device_frame: Option<u64>,
    #[cfg(feature = "action-maps")]
    published_action_frame: Option<u64>,
    #[cfg(feature = "action-maps")]
    pub(crate) rebind_suppression: crate::rebind::suppression::RebindSuppression,
    pub(crate) physical: PhysicalDevices,
    layouts: crate::layout::LayoutTable,
    #[cfg(feature = "action-maps")]
    pub action_maps: ActionMapSet,
    #[cfg(feature = "action-maps")]
    project_definitions: ActionMapSet,
    #[cfg(feature = "action-maps")]
    project_accessibility: crate::accessibility::AuthoredAccessibility,
    #[cfg(feature = "action-maps")]
    asset_maps: HashMap<String, ActionMapSet>,
    #[cfg(feature = "action-maps")]
    pub(crate) users: UserRegistry,
    #[cfg(feature = "action-maps")]
    pub(crate) fixed_readers: crate::fixed::FixedReaders,
    /// The motor curves each user's devices play, sampled at every poll.
    #[cfg(feature = "action-maps")]
    playing_curves: Vec<haptics::RumbleCurves>,
    /// The game's rumble setting, applied to every user's haptics calls.
    #[cfg(feature = "action-maps")]
    rumble: haptics::RumbleSetting,
    #[cfg(feature = "action-maps")]
    pub simulate_touch: bool,
    /// Whether the keyboard drives no action, while a text session types.
    #[cfg(feature = "action-maps")]
    gameplay_keys_blocked: bool,
    /// Whether a text session holds the game's text input; injected text
    /// reaches the keyboard only while one does.
    text_input_claimed: bool,
    /// The scripts' open text sessions, which set the two fields above.
    pub(crate) text_sessions: crate::text_session::TextSessions,
    pub gestures: std::sync::Arc<std::sync::Mutex<crate::gesture::GestureRecognizer>>,
    pub(crate) multi_tap: crate::multi_tap::PointerMultiTapTracker,
    pub(crate) ui_actions_enabled: bool,
    #[cfg(feature = "action-maps")]
    pub(crate) prev_ui_nav_direction: Option<crate::ui_bridge::UINavigateDirection>,
    #[cfg(not(feature = "action-maps"))]
    pub(crate) fallback_cursor_contexts: Vec<crate::ui_bridge::FallbackCursorEntry>,
    pub(crate) known_cursor_windows: HashSet<u64>,
    pub(crate) custom_cursor_images: bool,
    motion_sensors_enabled: bool,
    motion_sensors_unsupported_warned: bool,
    scratch: InputScratch,
}

#[cfg(feature = "action-maps")]
pub(crate) struct PreparedInputConfig {
    interner: ControlPathInterner,
    project_definitions: ActionMapSet,
    project_accessibility: crate::accessibility::AuthoredAccessibility,
    action_maps: ActionMapSet,
    accessibility_config: AccessibilityConfig,
    log_capacity: usize,
    simulate_touch: bool,
}

/// Script-facing input service resource backed by [`InputState`].
pub struct Input {
    pub(crate) state: InputState,
}

impl Resource for Input {}

impl Input {
    pub(crate) fn new() -> Self {
        Self {
            state: InputState::new(),
        }
    }

    pub fn frame_number(&self) -> u64 {
        self.state.frame
    }

    /// Copies the pan gestures recognized on `window` during the latest frame into `destination`, returning the total
    /// available count. At most `destination.len()` entries are written.
    pub fn read_pan_gestures(&self, window: acacia_core::WindowId, destination: &mut [crate::PanGesture]) -> usize {
        self.state.read_pan_gestures(window, destination)
    }

    /// Copies the pinch gestures recognized on `window` during the latest frame into `destination`, returning the total
    /// available count. At most `destination.len()` entries are written.
    pub fn read_pinch_gestures(&self, window: acacia_core::WindowId, destination: &mut [crate::PinchGesture]) -> usize {
        self.state.read_pinch_gestures(window, destination)
    }

    /// Whether motion sensors (gyroscope, accelerometer and attitude sensor)
    /// have been requested. Off by default on every platform.
    pub fn motion_sensors_enabled(&self) -> bool {
        self.state.motion_sensors_enabled()
    }

    /// Turns motion sensors on or off. Enabling is a request that never fails:
    /// on a platform without sensors permission reads `Denied` and a warning is
    /// logged once; on the web, enabling outside a user gesture leaves
    /// permission `Pending` until the next gesture. Disabling stops platform
    /// sensor listeners and disconnects the sensor devices.
    pub fn set_motion_sensors_enabled(&mut self, enabled: bool) {
        self.state.set_motion_sensors_enabled(enabled);
    }

    /// Whether the app may read the device's motion sensors.
    pub fn motion_sensor_permission(&self) -> crate::MotionSensorPermission {
        self.state.motion_sensor_permission()
    }
}

#[cfg(feature = "action-maps")]
impl Input {
    pub fn primary_user(&self) -> crate::InputUser {
        self.state.primary_user()
    }

    pub fn users(&self) -> impl Iterator<Item = crate::InputUser> + '_ {
        self.state.users()
    }

    pub fn user_at(&self, index: u32) -> Option<crate::InputUser> {
        self.state.user_at(index)
    }

    pub fn add_user(&mut self) -> Result<crate::InputUser, crate::InputUserError> {
        self.state.add_user()
    }

    pub fn remove_user(&mut self, user: crate::InputUser) -> Result<(), crate::InputUserError> {
        self.state.remove_user(user)
    }

    pub fn pair(&mut self, user: crate::InputUser, device: InputDeviceId) -> Result<(), crate::InputUserError> {
        self.state.pair(user, device)
    }

    pub fn unpair(&mut self, user: crate::InputUser, device: InputDeviceId) -> Result<(), crate::InputUserError> {
        self.state.unpair(user, device)
    }

    pub fn set_scheme(&mut self, user: crate::InputUser, name: &str) -> Result<(), crate::InputUserError> {
        self.state.set_scheme(user, name)
    }

    pub fn device_is_eligible(&self, user: crate::InputUser, device: InputDeviceId) -> bool {
        self.state.device_is_eligible(user, device)
    }

    pub fn rumble(
        &mut self,
        user: crate::InputUser,
        low: f32,
        high: f32,
        duration: f64,
    ) -> Result<(), InputRumbleError> {
        self.state.rumble(user, low, high, duration)
    }

    pub fn stop_rumble(&mut self, user: crate::InputUser) -> Result<(), crate::InputUserError> {
        self.state.stop_rumble(user)
    }

    pub fn rumble_triggers(
        &mut self,
        user: crate::InputUser,
        left: f32,
        right: f32,
        duration: f64,
    ) -> Result<(), InputRumbleError> {
        self.state.rumble_triggers(user, left, right, duration)
    }

    pub fn rumble_curves(
        &mut self,
        user: crate::InputUser,
        low: &acacia_curve::Curve<f32>,
        high: &acacia_curve::Curve<f32>,
    ) -> Result<(), InputRumbleError> {
        self.state.rumble_curves(user, low, high)
    }

    pub fn set_trigger_effect(
        &mut self,
        user: crate::InputUser,
        trigger: crate::GamepadTrigger,
        effect: crate::InputTriggerEffect,
    ) -> Result<(), InputRumbleError> {
        self.state.set_trigger_effect(user, trigger, effect)
    }

    pub fn set_light_bar_color(
        &mut self,
        user: crate::InputUser,
        color: acacia_core::Color,
    ) -> Result<(), InputRumbleError> {
        self.state.set_light_bar_color(user, color)
    }

    /// Whether rumble reaches any device: the game's rumble setting, on
    /// until a script turns it off.
    pub fn rumble_enabled(&self) -> bool {
        self.state.rumble_enabled()
    }

    /// Turns rumble on or off for every user. Off, every motor, motor curve,
    /// trigger motor and trigger effect call still checks its arguments but
    /// reaches no device, and turning it off stops what plays.
    pub fn set_rumble_enabled(&mut self, enabled: bool) {
        self.state.set_rumble_enabled(enabled);
    }

    /// The fraction, 0 to 1, every motor, motor curve, trigger motor and
    /// trigger effect strength is multiplied by; 1 until set.
    pub fn rumble_strength(&self) -> f32 {
        self.state.rumble_strength()
    }

    /// Sets the fraction later haptics calls, and the playing motor curves'
    /// next samples, are multiplied by.
    pub fn set_rumble_strength(&mut self, strength: f32) -> Result<(), InputRumbleError> {
        self.state.set_rumble_strength(strength)
    }

    pub fn binding_count(
        &self,
        user: crate::InputUser,
        action: ActionId,
        scheme: &str,
    ) -> Result<usize, crate::BindingError> {
        self.state.binding_count(user, action, scheme)
    }

    pub fn binding_slot_by_id(
        &self,
        user: crate::InputUser,
        action: ActionId,
        scheme: &str,
        id: &str,
        part: crate::InputCompositePart,
    ) -> Result<crate::InputBindingSlot, crate::BindingError> {
        self.state.binding_slot_by_id(user, action, scheme, id, part)
    }

    pub fn binding_usage(&self, slot: &crate::InputBindingSlot) -> Result<Option<&str>, crate::BindingError> {
        self.state.binding_usage(slot)
    }

    pub fn binding_device(&self, slot: &crate::InputBindingSlot) -> Result<Option<InputDeviceId>, crate::BindingError> {
        self.state.binding_device(slot)
    }

    pub fn binding_slot(
        &self,
        user: crate::InputUser,
        action: ActionId,
        scheme: &str,
        index: u32,
        part: crate::InputCompositePart,
    ) -> Result<crate::InputBindingSlot, crate::BindingError> {
        self.state.binding_slot(user, action, scheme, index, part)
    }

    pub fn binding_is_valid(&self, slot: &crate::InputBindingSlot) -> bool {
        self.state.binding_is_valid(slot)
    }

    pub fn binding_index(&self, slot: &crate::InputBindingSlot) -> Result<u32, crate::BindingError> {
        self.state.binding_index(slot)
    }

    pub fn binding_default_path(&self, slot: &crate::InputBindingSlot) -> Result<&str, crate::BindingError> {
        self.state.binding_default_path(slot)
    }

    pub fn binding_path(&self, slot: &crate::InputBindingSlot) -> Result<&str, crate::BindingError> {
        self.state.binding_path(slot)
    }

    pub fn binding_is_overridden(&self, slot: &crate::InputBindingSlot) -> Result<bool, crate::BindingError> {
        self.state.binding_is_overridden(slot)
    }

    pub fn override_binding(&mut self, slot: &crate::InputBindingSlot, path: &str) -> Result<(), crate::BindingError> {
        self.state.override_binding(slot, path)
    }

    pub fn reset_binding(&mut self, slot: &crate::InputBindingSlot) -> Result<(), crate::BindingError> {
        self.state.reset_binding(slot)
    }

    pub fn reset_all_bindings(&mut self, user: crate::InputUser) -> Result<(), crate::BindingError> {
        self.state.reset_all_bindings(user)
    }

    pub fn start_rebind(
        &mut self,
        slot: &crate::InputBindingSlot,
        options: crate::InputRebindOptions,
    ) -> Result<crate::InputRebind, crate::BindingError> {
        self.state.start_rebind(slot, options)
    }

    pub fn rebind_status(&self, handle: crate::InputRebind) -> Option<&crate::rebind::InputRebindStatus> {
        self.state.rebind_status(handle)
    }

    pub fn rebind_candidate(&self, handle: crate::InputRebind) -> Option<&str> {
        self.state.rebind_candidate(handle)
    }

    pub fn rebind_swapped_with(&self, handle: crate::InputRebind) -> Option<&crate::InputBindingSlot> {
        self.state.rebind_swapped_with(handle)
    }

    pub fn rebind_slot(&self, handle: crate::InputRebind) -> Option<&crate::InputBindingSlot> {
        self.state.rebind_slot(handle)
    }

    pub fn cancel_rebind(&mut self, handle: crate::InputRebind) -> bool {
        self.state.cancel_rebind(handle)
    }

    pub fn try_find_binding_conflict(
        &self,
        slot: &crate::InputBindingSlot,
        path: &str,
    ) -> Result<Option<crate::InputBindingSlot>, crate::BindingError> {
        self.state.try_find_binding_conflict(slot, path)
    }

    pub fn apply_rebind_candidate(
        &mut self,
        slot: &crate::InputBindingSlot,
        path: &str,
        policy: crate::InputConflictPolicy,
    ) -> Result<Option<crate::InputBindingSlot>, crate::BindingError> {
        self.state.apply_rebind_candidate(slot, path, policy)
    }

    pub fn save_binding_overrides(
        &self,
        user: crate::InputUser,
    ) -> Result<crate::rebind::InputBindingOverrides, crate::BindingError> {
        self.state.save_binding_overrides(user)
    }

    pub fn parse_binding_overrides(&self, source: &str) -> crate::rebind::InputBindingOverrides {
        self.state.parse_binding_overrides(source)
    }

    pub fn load_binding_overrides(
        &mut self,
        user: crate::InputUser,
        overrides: &crate::rebind::InputBindingOverrides,
    ) -> Result<Vec<crate::InputOverrideIssue>, crate::BindingError> {
        self.state.load_binding_overrides(user, overrides)
    }
}

#[derive(Default)]
struct InputScratch {
    events: Vec<RawInputEvent>,
    text_events: Vec<crate::raw::TextInputEvent>,
    #[cfg(feature = "action-maps")]
    synthetic_events: Vec<RawInputEvent>,
    #[cfg(feature = "action-maps")]
    current_device_ids: HashSet<InputDeviceId>,
    #[cfg(feature = "action-maps")]
    provider_actions: Vec<crate::provider::ProviderActionEvent>,
    drive_desired_control_ids: Vec<ControlId>,
    drive_release_control_ids: Vec<ControlId>,
}

impl InputState {
    pub fn of(input: &Input) -> &Self {
        &input.state
    }

    pub fn of_mut(input: &mut Input) -> &mut Self {
        &mut input.state
    }

    pub fn into_input(self) -> Input {
        Input { state: self }
    }

    pub fn from_input(input: Input) -> Self {
        input.state
    }

    pub fn new() -> Self {
        Self {
            interner: ControlPathInterner::new(),
            raw_state: RawDeviceState::new(),
            providers: InputProviderRegistry::new(),
            frame: 0,
            time: 0.0,
            frame_delta: 0.0,
            known_devices: HashMap::default(),
            rejected_events: Vec::new(),
            pending_device_changes: Vec::new(),
            #[cfg(feature = "action-maps")]
            pending_unpaired_device_uses: Vec::new(),
            #[cfg(feature = "action-maps")]
            pending_rebind_finished: Vec::new(),
            #[cfg(feature = "action-maps")]
            scheme_event_cursor: 0,
            #[cfg(feature = "action-maps")]
            engine_scheme_cursor: 0,
            published_device_frame: None,
            #[cfg(feature = "action-maps")]
            published_action_frame: None,
            #[cfg(feature = "action-maps")]
            rebind_suppression: crate::rebind::suppression::RebindSuppression::default(),
            physical: PhysicalDevices::default(),
            layouts: crate::layouts::builtin_layouts(),
            #[cfg(feature = "action-maps")]
            action_maps: ActionMapSet::new(),
            #[cfg(feature = "action-maps")]
            project_definitions: ActionMapSet::new(),
            #[cfg(feature = "action-maps")]
            project_accessibility: crate::accessibility::AuthoredAccessibility::default(),
            #[cfg(feature = "action-maps")]
            asset_maps: HashMap::default(),
            #[cfg(feature = "action-maps")]
            users: UserRegistry::new(120, AccessibilityConfig::default()),
            #[cfg(feature = "action-maps")]
            fixed_readers: crate::fixed::FixedReaders::default(),
            #[cfg(feature = "action-maps")]
            playing_curves: Vec::new(),
            #[cfg(feature = "action-maps")]
            rumble: haptics::RumbleSetting::default(),
            #[cfg(feature = "action-maps")]
            simulate_touch: false,
            #[cfg(feature = "action-maps")]
            gameplay_keys_blocked: false,
            text_input_claimed: false,
            text_sessions: Default::default(),
            gestures: std::sync::Arc::new(std::sync::Mutex::new(crate::gesture::GestureRecognizer::new())),
            multi_tap: crate::multi_tap::PointerMultiTapTracker::default(),
            ui_actions_enabled: false,
            #[cfg(feature = "action-maps")]
            prev_ui_nav_direction: None,
            #[cfg(not(feature = "action-maps"))]
            fallback_cursor_contexts: Vec::new(),
            known_cursor_windows: HashSet::default(),
            custom_cursor_images: false,
            motion_sensors_enabled: false,
            motion_sensors_unsupported_warned: false,
            scratch: InputScratch::default(),
        }
    }

    #[cfg(feature = "action-maps")]
    pub fn with_config(config: &InputConfig) -> Result<Self, crate::config::InputConfigError> {
        if !config.maps.is_empty() {
            return Err(crate::config::InputConfigError::SettingsMaps);
        }
        let mut resource = Self::new();
        let (definitions, accessibility, capacity) = config.build(&mut resource.interner)?;
        resource.project_definitions = definitions.clone();
        resource.project_accessibility = config.authored_accessibility()?;
        resource.action_maps = definitions;
        resource.users = UserRegistry::new(capacity, accessibility);
        resource.simulate_touch = config.simulate_touch.unwrap_or(false);
        Ok(resource)
    }

    #[cfg(feature = "action-maps")]
    pub fn reload_config(&mut self, config: &InputConfig) -> Result<(), crate::config::InputConfigError> {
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
        let action_maps = self.merge_asset_maps(project_definitions.clone(), None)?;
        let project_accessibility = config.authored_accessibility()?;
        let accessibility_config =
            crate::accessibility::resolve_authored_accessibility(&project_accessibility, &action_maps);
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
        self.users
            .update_config(prepared.log_capacity, prepared.accessibility_config);
        self.simulate_touch = prepared.simulate_touch;
        if self.ui_actions_enabled {
            crate::ui_actions::ensure_ui_action_map(&mut self.action_maps);
        }
        self.refresh_user_schemes();
    }

    pub fn motion_sensors_enabled(&self) -> bool {
        self.motion_sensors_enabled
    }

    pub fn set_motion_sensors_enabled(&mut self, enabled: bool) {
        self.motion_sensors_enabled = enabled;
        self.providers.set_motion_sensors_enabled(enabled);
        if self.frame > 0 {
            self.maybe_warn_motion_sensors_unavailable();
        }
    }

    pub(crate) fn maybe_warn_motion_sensors_unavailable(&mut self) {
        if self.motion_sensors_enabled
            && self.providers.motion_sensor_permission().is_none()
            && !self.motion_sensors_unsupported_warned
        {
            self.motion_sensors_unsupported_warned = true;
            tracing::warn!("Motion sensors are unavailable on this platform");
        }
    }

    pub fn motion_sensor_permission(&self) -> crate::MotionSensorPermission {
        self.providers
            .motion_sensor_permission()
            .unwrap_or(crate::MotionSensorPermission::Denied)
    }

    pub fn set_provider(&mut self, mut provider: Box<dyn InputProvider>) {
        if self.motion_sensors_enabled {
            provider.set_motion_sensors_enabled(true);
        }
        self.providers.replace_with(provider);
    }

    pub fn add_provider(&mut self, mut provider: Box<dyn InputProvider>) {
        if self.motion_sensors_enabled {
            provider.set_motion_sensors_enabled(true);
        }
        self.providers.add(provider);
    }

    /// The device layouts: the built-in ones and any a provider added.
    pub fn layouts(&self) -> &crate::layout::LayoutTable {
        &self.layouts
    }

    /// Adds a provider's layout files. Add them before its devices connect:
    /// a device takes its layout, and every layout that one extends, when it
    /// connects.
    pub fn add_layouts(
        &mut self,
        files: impl IntoIterator<Item = crate::layout::LayoutFile>,
    ) -> Result<(), crate::layout::LayoutError> {
        self.layouts = self.layouts.with(files)?;
        Ok(())
    }

    /// Copies the pan gestures recognized on `window` during the latest frame into `destination`, returning the total
    /// available count. At most `destination.len()` entries are written.
    pub fn read_pan_gestures(&self, window: acacia_core::WindowId, destination: &mut [crate::PanGesture]) -> usize {
        let Ok(rec) = self.gestures.lock() else {
            return 0;
        };
        let Some(frame) = rec.gameplay_frame(window.value()) else {
            return 0;
        };
        let count = frame.pans.len();
        let copy_len = count.min(destination.len());
        destination[..copy_len].copy_from_slice(&frame.pans[..copy_len]);
        count
    }

    /// Copies the pinch gestures recognized on `window` during the latest frame into `destination`, returning the total
    /// available count. At most `destination.len()` entries are written.
    pub fn read_pinch_gestures(&self, window: acacia_core::WindowId, destination: &mut [crate::PinchGesture]) -> usize {
        let Ok(rec) = self.gestures.lock() else {
            return 0;
        };
        let Some(frame) = rec.gameplay_frame(window.value()) else {
            return 0;
        };
        let count = frame.pinches.len();
        let copy_len = count.min(destination.len());
        destination[..copy_len].copy_from_slice(&frame.pinches[..copy_len]);
        count
    }
}

impl Default for InputState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(feature = "action-maps")]
mod action_mode;
mod device_reads;
mod drive;
mod engine_events;
mod event_processing;
#[cfg(feature = "action-maps")]
mod platform_users;
#[cfg(feature = "action-maps")]
mod resolution;
mod resource;
#[cfg(feature = "action-maps")]
mod users;
mod validation;

pub use event_processing::process_raw_event;
#[cfg(feature = "action-maps")]
use event_processing::{apply_detected_scheme, detect_scheme, presses};

// ---------------------------------------------------------------------------
// input_poll system
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
pub fn input_poll(
    mut input: acacia_ecs::system::param::ResMut<Input>,
    mut pending: acacia_ecs::system::param::ResMut<PendingInputProviders>,
    time: Option<acacia_ecs::system::param::Res<acacia_app::Time>>,
    mut cursor: Option<acacia_ecs::system::param::ResMut<crate::cursor::CursorState>>,
    pointer_caps: Option<acacia_ecs::system::param::Res<crate::pointer::PointerCapabilities>>,
    feed: Option<acacia_ecs::system::param::Res<acacia_input_core::window_feed::WindowFramesFeed>>,
    mut engine_events: Option<acacia_ecs::system::param::ResMut<acacia_events::EngineEventQueue>>,
    mut device_changes: EventWriter<crate::InputDeviceChange>,
    #[cfg(feature = "action-maps")] (mut unpaired_uses, mut rebind_finished, mut action_events, mut scheme_changes): (
        EventWriter<InputUnpairedDeviceUse>,
        EventWriter<crate::InputRebindFinished>,
        EventWriter<ActionEvent>,
        EventWriter<ControlSchemeChanged>,
    ),
) {
    let input = InputState::of_mut(&mut input);
    if !pending.0.is_empty() {
        for provider in pending.0.drain(..) {
            input.add_provider(provider);
        }
    }
    if input.ui_actions_enabled {
        input.enable_ui_actions();
    }
    let delta = time.as_deref().map_or(0.0, |time| f64::from(time.delta_time()));
    if let Err(error) = input.poll_tick(delta) {
        tracing::warn!(?error, "Input poll rejected malformed input");
        return;
    }
    if let Some(caps) = pointer_caps {
        input.custom_cursor_images = caps.custom_images;
    }
    if let Some(feed) = feed.as_deref() {
        input
            .multi_tap
            .set_thresholds(feed.double_click.interval_secs, feed.double_click.slop_logical);
        for win in &feed.windows {
            input.known_cursor_windows.insert(win.window);
            if let Ok(mut rec) = input.gestures.lock() {
                rec.recognize_gameplay(win.window, win.scale_factor, &win.pointers);
            }
        }
    }
    if let Some(queue) = engine_events.as_deref_mut() {
        input.publish_pending_engine_events(queue);
    }
    for change in &input.pending_device_changes {
        device_changes.send_current(change.clone());
    }
    if let Some(cursor) = cursor.as_deref_mut() {
        let custom_images = input.custom_cursor_images;
        input.resolve_window_cursors(cursor, custom_images);
    }
    #[cfg(feature = "action-maps")]
    {
        for (_, state) in input.users.iter() {
            for event in &state.pending_scheme_changes {
                if event.frame >= input.scheme_event_cursor && event.frame < input.frame {
                    scheme_changes.send_current(event.clone());
                }
            }
        }
        input.scheme_event_cursor = input.frame;
        action_events::publish_action_events(input, &mut action_events);
        for event in &input.pending_unpaired_device_uses {
            unpaired_uses.send_current(event.clone());
        }
        for event in input.pending_rebind_finished.drain(..) {
            if let Some(queue) = engine_events.as_deref_mut() {
                engine_events::push_rebind_finished(queue, &event);
            }
            rebind_finished.send_current(event);
        }
        for state in input.users.iter_mut() {
            for event in state.rebind_operations.finished.drain(..) {
                if let Some(queue) = engine_events.as_deref_mut() {
                    engine_events::push_rebind_finished(queue, &event);
                }
                rebind_finished.send_current(event);
            }
        }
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
        if app.world.get_resource::<Input>().is_none() {
            #[allow(unused_mut)]
            let mut resource = InputState::new();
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
            app.add_resource(resource.into_input());
        }
        app.register_settings::<crate::InputSettings>();
        if app.world.get_resource::<crate::cursor::CursorState>().is_none() {
            app.add_resource(crate::cursor::CursorState::new());
        }
        if app
            .world
            .get_resource::<acacia_input_core::window_feed::WindowFramesFeed>()
            .is_none()
        {
            app.add_resource(acacia_input_core::window_feed::WindowFramesFeed::default());
        }
        app.add_event::<crate::InputDeviceChange>();
        #[cfg(feature = "action-maps")]
        {
            app.add_event::<ControlSchemeChanged>();
            app.add_event::<ActionEvent>();
            app.add_event::<InputUnpairedDeviceUse>();
            app.add_event::<crate::InputRebindFinished>();
        }
        app.schedule
            .add_system_to_set(Phase::EarlyUpdate, INPUT_POLL_SET, input_poll);
        app.schedule
            .configure_set_order(Phase::EarlyUpdate, WINDOW_INPUT_FEED_SET, INPUT_POLL_SET);
        app.schedule
            .configure_set_order(Phase::EarlyUpdate, INPUT_POLL_SET, "script_network_pump");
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

#[cfg(feature = "action-maps")]
mod touch_simulation;

#[cfg(feature = "action-maps")]
mod unpaired;

#[cfg(feature = "action-maps")]
mod bindings;

#[cfg(feature = "action-maps")]
mod rebinding;

#[cfg(feature = "action-maps")]
mod conflicts;

#[cfg(feature = "action-maps")]
mod persistence;

#[cfg(feature = "action-maps")]
mod action_events;
#[cfg(feature = "action-maps")]
pub use action_events::{ActionEvent, InputActionEvent};

#[cfg(feature = "action-maps")]
mod fixed_input;
#[cfg(feature = "action-maps")]
pub use fixed_input::FixedInput;

#[cfg(feature = "action-maps")]
mod haptics;
#[cfg(feature = "action-maps")]
pub use haptics::InputRumbleError;
